use crate::{
    avatar::{AvatarCache, AvatarKey},
    data::{Outcome, Player},
    lcu_service::{LcuConnectionState, LcuEvent, LcuSnapshot},
    rules::{Factor, Group, Mode, ResultRow, Room, Stats, Vote, draw},
};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomModePreset {
    Pairs5,
    Solo,
    Custom10,
}

impl RoomModePreset {
    pub fn as_index(self) -> i32 {
        match self {
            Self::Pairs5 => 0,
            Self::Solo => 1,
            Self::Custom10 => 2,
        }
    }

    pub fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::Solo,
            2 => Self::Custom10,
            _ => Self::Pairs5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pairs5 => "5人 2+2+1（单人×2）",
            Self::Solo => "个人赛",
            Self::Custom10 => "10人红蓝双组（各2+2+1）",
        }
    }

    pub fn to_rules_mode(self) -> Mode {
        match self {
            Self::Solo => Mode::Solo,
            Self::Pairs5 | Self::Custom10 => Mode::Pairs,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawTiming {
    BeforeQueue,
    ChampSelect,
    InGame,
    BeforeSettle,
    Manual,
}

impl DrawTiming {
    pub fn as_index(self) -> i32 {
        match self {
            Self::BeforeQueue => 0,
            Self::ChampSelect => 1,
            Self::InGame => 2,
            Self::BeforeSettle => 3,
            Self::Manual => 4,
        }
    }

    pub fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::ChampSelect,
            2 => Self::InGame,
            3 => Self::BeforeSettle,
            4 => Self::Manual,
            _ => Self::BeforeQueue,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BeforeQueue => "匹配前",
            Self::ChampSelect => "选人阶段",
            Self::InGame => "进入游戏",
            Self::BeforeSettle => "结算前",
            Self::Manual => "手动抽签",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct RoomMember {
    pub name: String,
    pub side: u16,
    pub profile_icon_id: Option<u64>,
    pub lcu_player: Option<Player>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberSettlementDetail {
    pub seat: usize,
    pub name: String,
    pub side: u16,
    pub profile_icon_id: Option<u64>,
    pub champion_id: u64,
    pub champion_label: String,
    pub raw_damage: u32,
    pub factor_hundredths: u16,
    pub group_multiplier: u8,
    pub points100: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupSettlementDetail {
    pub group_label: String,
    pub side: u16,
    pub rank_in_side: usize,
    pub multiplier: u8,
    pub points100: u64,
    pub winner: bool,
    pub members: Vec<MemberSettlementDetail>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchRecord {
    pub round_seq: u32,
    pub game_id: u64,
    pub mode_label: String,
    pub is_remake: bool,
    pub from_lcu: bool,
    pub groups: Vec<GroupSettlementDetail>,
    pub winner_summary: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionPlayerStat {
    pub seat: usize,
    pub name: String,
    pub side: u16,
    pub profile_icon_id: Option<u64>,
    pub is_host: bool,
    pub factor_hundredths: u16,
    pub games: u64,
    pub wins: u64,
    pub win_rate_pct: f64,
    pub total_raw: u64,
    pub avg_raw: f64,
    pub max_raw: u32,
    pub total_points100: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawnMemberView {
    pub seat: usize,
    pub name: String,
    pub factor_hundredths: u16,
    pub is_host: bool,
    pub profile_icon_id: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawnGroupView {
    pub group_label: String,
    pub side: u16,
    pub multiplier: u8,
    pub members: Vec<DrawnMemberView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoterRowView {
    pub seat: usize,
    pub name: String,
    pub profile_icon_id: Option<u64>,
    pub is_host: bool,
    pub is_excluded: bool,
    pub ballot: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingVoteView {
    pub target_seat: usize,
    pub target_name: String,
    pub factor_hundredths: u16,
    pub yes_count: usize,
    pub no_count: usize,
    pub needed: usize,
    pub eligible: usize,
    pub voters: Vec<VoterRowView>,
}

pub fn format_int_commas(value: u64) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn format_points100(points100: u64) -> String {
    let whole = points100 / 100;
    let frac = points100 % 100;
    format!("{}.{:02}", format_int_commas(whole), frac)
}

pub fn format_factor(hundredths: u16) -> String {
    format!("{}.{:02}", hundredths / 100, hundredths % 100)
}

pub fn champion_label(champion_id: u64) -> String {
    if champion_id == 0 {
        return "手动录入".into();
    }
    match champion_id {
        1 => "安妮",
        18 => "崔丝塔娜",
        21 => "厄运小姐",
        22 => "艾希",
        25 => "莫甘娜",
        45 => "维迦",
        51 => "凯特琳",
        53 => "布里茨",
        63 => "布兰德",
        81 => "伊泽瑞尔",
        99 => "拉克丝",
        101 => "泽拉斯",
        103 => "阿狸",
        110 => "韦鲁斯",
        115 => "吉格斯",
        126 => "杰斯",
        134 => "辛德拉",
        145 => "卡莎",
        147 => "萨勒芬妮",
        202 => "烬",
        222 => "金克丝",
        236 => "卢锡安",
        517 => "塞拉斯",
        777 => "永恩",
        _ => return format!("英雄 #{champion_id}"),
    }
    .to_owned()
}

pub fn rank_label(rank: usize) -> String {
    match rank {
        1 => "第 1 名".into(),
        2 => "第 2 名".into(),
        3 => "第 3 名".into(),
        n => format!("第 {n} 名"),
    }
}

pub fn avatar_initial(name: &str) -> String {
    let trimmed = name
        .trim()
        .strip_prefix("蓝·")
        .or_else(|| name.trim().strip_prefix("红·"))
        .unwrap_or(name.trim());
    trimmed
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into())
}

const DEMO_PROFILE_ICONS: [u64; 10] = [29, 502, 588, 685, 744, 508, 657, 785, 931, 1114];
const DEMO_CHAMPION_IDS: [u64; 10] = [222, 99, 81, 51, 202, 115, 101, 25, 103, 110];

pub struct AppController {
    pub lcu: LcuSnapshot,
    pub avatars: AvatarCache,
    pub members: Vec<RoomMember>,
    pub host_index: usize,
    pub mode_preset: RoomModePreset,
    pub draw_timing: DrawTiming,
    pub manual_locked: bool,
    pub in_game_locked: bool,
    room: Option<Room>,
    next_local_game_id: u64,
    next_round_seq: u32,
    settled_lcu_games: HashSet<u64>,
    pub damage_inputs: Vec<String>,
    pub champion_ids: Vec<u64>,
    pub champion_labels: Vec<String>,
    max_raw_per_seat: Vec<u32>,
    pub history: Vec<MatchRecord>,
    pub last_settlement: Option<MatchRecord>,
    pub vote_draft_target: Option<usize>,
    pub vote_draft_factor_text: String,
    pub last_vote_notice: String,
    pub last_vote_notice_is_success: bool,
    pub toast: String,
    pub toast_is_error: bool,
    pub auto_sync_done: bool,
    pub is_demo_room: bool,
    pub user_pinned_solo: bool,
    pub profile_backdrop_skin_id: Option<u64>,
    pub profile_backdrop_skin_name: Option<String>,
}

struct PreservedMember {
    lcu_player: Option<Player>,
    name: String,
    factor: Factor,
    stats: Stats,
    max_raw: u32,
}

enum LobbySyncDiff {
    MetadataOnly,
    HostOnly(usize),
    RosterOrSide,
}

impl Default for AppController {
    fn default() -> Self {
        Self::new()
    }
}

impl AppController {
    pub fn new() -> Self {
        Self {
            lcu: LcuSnapshot::default(),
            avatars: AvatarCache::default(),
            members: Vec::new(),
            host_index: 0,
            mode_preset: RoomModePreset::Pairs5,
            draw_timing: DrawTiming::BeforeQueue,
            manual_locked: false,
            in_game_locked: false,
            room: None,
            next_local_game_id: 1,
            next_round_seq: 1,
            settled_lcu_games: HashSet::new(),
            damage_inputs: Vec::new(),
            champion_ids: Vec::new(),
            champion_labels: Vec::new(),
            max_raw_per_seat: Vec::new(),
            history: Vec::new(),
            last_settlement: None,
            vote_draft_target: None,
            vote_draft_factor_text: "1.20".into(),
            last_vote_notice: String::new(),
            last_vote_notice_is_success: false,
            toast: String::new(),
            toast_is_error: false,
            auto_sync_done: false,
            is_demo_room: false,
            user_pinned_solo: false,
            profile_backdrop_skin_id: None,
            profile_backdrop_skin_name: None,
        }
    }

    pub fn profile_backdrop_status_text(&self) -> String {
        match (
            self.profile_backdrop_skin_id,
            self.profile_backdrop_skin_name.as_deref(),
        ) {
            (Some(id), Some(name)) => format!("已同步生涯原画 · {name} (#{id})"),
            (Some(id), None) => format!("已同步生涯原画 · 皮肤 #{id}"),
            (None, _) => "未检测到生涯原画（使用纯色暖画布）".into(),
        }
    }

    pub fn workflow_step(&self) -> i32 {
        if self.members.is_empty() {
            1
        } else if self.in_game_locked {
            4
        } else if self.has_locked_groups() {
            3
        } else {
            2
        }
    }

    pub fn can_draw_groups(&self) -> bool {
        if (self.in_game_locked || self.manual_locked) && self.has_locked_groups() {
            return false;
        }
        self.room.is_some() && self.room_valid_for_mode().is_ok()
    }

    pub fn shuffled_preview_groups(&self) -> Vec<DrawnGroupView> {
        let sides: Vec<u16> = self.members.iter().map(|m| m.side).collect();
        let Some(groups) = draw(&sides, self.mode_preset.to_rules_mode()) else {
            return self.drawn_groups_view();
        };
        self.label_groups(&groups)
    }

    pub fn topbar_status_text(&self) -> String {
        match self.lcu.connection {
            LcuConnectionState::Connected(_) => {
                if self.lcu.lobby_count > 0 && self.lcu.mode_label != "未进入大厅" {
                    if self.auto_sync_done && !self.is_demo_room {
                        format!(
                            "{} · 自动同步（{} 人）",
                            self.lcu.mode_label, self.lcu.lobby_count
                        )
                    } else {
                        format!("{} · {} 人", self.lcu.mode_label, self.lcu.lobby_count)
                    }
                } else {
                    format!("已连接 · {}", self.lcu.phase_label)
                }
            }
            LcuConnectionState::ElevationRequired => "需管理员权限".into(),
            LcuConnectionState::Initializing => "客户端启动中".into(),
            LcuConnectionState::Waiting => "等待客户端".into(),
        }
    }

    pub fn required_avatar_keys(&self) -> Vec<AvatarKey> {
        let mut keys = Vec::new();
        let mut push_unique = |k: AvatarKey| {
            if !self.avatars.contains(k) && !self.avatars.is_failed(k) && !keys.contains(&k) {
                keys.push(k);
            }
        };
        if let Some(id) = self.lcu.me_profile_icon_id {
            push_unique(AvatarKey::Summoner(id));
        }
        for m in &self.members {
            if let Some(id) = m.profile_icon_id {
                push_unique(AvatarKey::Summoner(id));
            }
        }
        for &cid in &self.champion_ids {
            if cid > 0 {
                push_unique(AvatarKey::Champion(cid));
            }
        }
        if let Some(rec) = &self.last_settlement {
            for g in &rec.groups {
                for m in &g.members {
                    if let Some(pid) = m.profile_icon_id {
                        push_unique(AvatarKey::Summoner(pid));
                    }
                    if m.champion_id > 0 {
                        push_unique(AvatarKey::Champion(m.champion_id));
                    }
                }
            }
        }
        keys
    }

    pub fn stage_title(&self) -> &'static str {
        if self.members.len() == 1 && self.mode_preset == RoomModePreset::Solo {
            return "单人体验 · 个人赛";
        }
        match self.mode_preset {
            RoomModePreset::Pairs5 => "五人分组 · 2+2+1",
            RoomModePreset::Solo => "个人伤害赛",
            RoomModePreset::Custom10 => "十人自定义 · 红蓝双组",
        }
    }

    pub fn top_win_leader(&self) -> (String, String) {
        let board = self.session_leaderboard();
        if let Some(top) = board.first().filter(|p| p.games > 0) {
            (
                top.name.clone(),
                format!(
                    "{} 胜 / {} 局 · {:.0}%",
                    top.wins, top.games, top.win_rate_pct
                ),
            )
        } else {
            ("—".into(), "尚无有效对局".into())
        }
    }

    pub fn top_single_game_damage(&self) -> (String, String) {
        let board = self.session_leaderboard();
        if let Some(best) = board
            .iter()
            .max_by_key(|p| p.max_raw)
            .filter(|p| p.max_raw > 0)
        {
            (
                format_int_commas(u64::from(best.max_raw)),
                format!("{} · 单局纪录", best.name),
            )
        } else {
            ("—".into(), "等待首局结算".into())
        }
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = msg.into();
        self.toast_is_error = is_error;
    }

    pub fn is_rules_locked(&self) -> bool {
        self.in_game_locked || self.manual_locked || self.has_locked_groups()
    }

    pub fn has_locked_groups(&self) -> bool {
        self.room.as_ref().is_some_and(|r| r.locked().is_some())
    }

    pub fn lock_status_label(&self) -> &'static str {
        if self.in_game_locked {
            "对局中自动锁定"
        } else if self.manual_locked {
            "房主已手动锁定"
        } else if self.has_locked_groups() {
            "已抽签待结算"
        } else {
            "未锁定 · 可编辑与投票"
        }
    }

    pub fn room_valid_for_mode(&self) -> Result<(), &'static str> {
        let n = self.members.len();
        match self.mode_preset {
            RoomModePreset::Custom10 => {
                let blue = self.members.iter().filter(|m| m.side == 100).count();
                let red = self.members.iter().filter(|m| m.side == 200).count();
                if n == 10 && blue == 5 && red == 5 {
                    Ok(())
                } else {
                    Err("10人红蓝模式需要蓝方 5 人 + 红方 5 人")
                }
            }
            RoomModePreset::Pairs5 => {
                if n == 1 {
                    Err("分组模式至少需要 2 人，当前 1 人请使用个人赛")
                } else if (2..=5).contains(&n) {
                    let all_same = self
                        .members
                        .first()
                        .is_some_and(|first| self.members.iter().all(|m| m.side == first.side));
                    if all_same {
                        Ok(())
                    } else {
                        Err("5人模式所有成员须在同一阵营")
                    }
                } else {
                    Err("请先同步或添加 2 至 5 名玩家（或加载演示房间）")
                }
            }
            RoomModePreset::Solo => {
                if (1..=5).contains(&n) {
                    let all_same = self
                        .members
                        .first()
                        .is_some_and(|first| self.members.iter().all(|m| m.side == first.side));
                    if all_same {
                        Ok(())
                    } else {
                        Err("个人赛所有成员须在同一阵营")
                    }
                } else if n == 10 {
                    let blue = self.members.iter().filter(|m| m.side == 100).count();
                    let red = self.members.iter().filter(|m| m.side == 200).count();
                    if blue == 5 && red == 5 {
                        Ok(())
                    } else {
                        Err("10人个人赛需要蓝红双方各 5 人")
                    }
                } else {
                    Err("请先同步或添加 1 至 5 名玩家（或加载演示房间）")
                }
            }
        }
    }

    fn snapshot_preserved_members(&self) -> Vec<PreservedMember> {
        self.members
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let factor = self
                    .room
                    .as_ref()
                    .and_then(|r| r.factors().get(i).copied())
                    .unwrap_or_else(|| Factor::from_hundredths(100).unwrap());
                let stats = self
                    .room
                    .as_ref()
                    .and_then(|r| r.stats().get(i).cloned())
                    .unwrap_or_default();
                let max_raw = *self.max_raw_per_seat.get(i).unwrap_or(&0);
                PreservedMember {
                    lcu_player: m.lcu_player.clone(),
                    name: m.name.clone(),
                    factor,
                    stats,
                    max_raw,
                }
            })
            .collect()
    }

    fn rebuild_room_preserving(
        &mut self,
        preserved: Option<&[PreservedMember]>,
        keep_history: bool,
    ) {
        if self.members.is_empty() {
            self.host_index = 0;
            self.room = None;
            self.vote_draft_target = None;
            self.max_raw_per_seat.clear();
        } else {
            if self.host_index >= self.members.len() {
                self.host_index = 0;
            }
            let sides: Vec<u16> = self.members.iter().map(|m| m.side).collect();
            let mut next_room = Room::new(sides, self.host_index);
            let mut next_max_raw = vec![0u32; self.members.len()];

            if let Some(prev_list) = preserved {
                let mut used = vec![false; prev_list.len()];
                let mut restored_factors = vec![None; self.members.len()];
                let mut restored_stats = vec![None; self.members.len()];
                for (new_idx, m) in self.members.iter().enumerate() {
                    let matched = prev_list
                        .iter()
                        .enumerate()
                        .find(|(j, old)| {
                            !used[*j]
                                && m.lcu_player.as_ref().is_some_and(|new_p| {
                                    old.lcu_player
                                        .as_ref()
                                        .is_some_and(|old_p| old_p.matches(new_p))
                                })
                        })
                        .or_else(|| {
                            (!m.name.is_empty() && m.name != "未命名").then(|| {
                                prev_list
                                    .iter()
                                    .enumerate()
                                    .find(|(j, old)| !used[*j] && old.name == m.name)
                            })?
                        });
                    if let Some((j, old)) = matched {
                        used[j] = true;
                        restored_factors[new_idx] = Some(old.factor);
                        restored_stats[new_idx] = Some(old.stats.clone());
                        next_max_raw[new_idx] = old.max_raw;
                    }
                }
                if let Some(r) = &mut next_room {
                    r.restore_factors_and_stats(&restored_factors, &restored_stats);
                }
            }

            self.room = next_room;
            self.max_raw_per_seat = next_max_raw;
            if let Some(t) = self.vote_draft_target
                && t >= self.members.len()
            {
                self.vote_draft_target = Some(0);
            }
            if self.vote_draft_target.is_none() {
                self.vote_draft_target = Some(self.members.len().saturating_sub(1));
            }
        }
        self.damage_inputs = vec![String::new(); self.members.len()];
        self.champion_ids = vec![0; self.members.len()];
        self.champion_labels = vec!["手动录入".into(); self.members.len()];
        self.manual_locked = false;
        self.in_game_locked = false;
        self.last_vote_notice.clear();
        if !keep_history {
            self.history.clear();
            self.last_settlement = None;
            self.next_local_game_id = 1;
            self.next_round_seq = 1;
        }
    }

    fn rebuild_room(&mut self) {
        self.rebuild_room_preserving(None, false);
    }

    fn apply_smart_mode_for_members(&mut self, prev_len: usize) {
        let new_len = self.members.len();
        let blue = self.members.iter().filter(|m| m.side == 100).count();
        let red = self.members.iter().filter(|m| m.side == 200).count();

        if new_len == 1 {
            self.mode_preset = RoomModePreset::Solo;
            self.user_pinned_solo = false;
            self.members[0].side = 100;
        } else if new_len == 10 && blue == 5 && red == 5 {
            self.mode_preset = RoomModePreset::Custom10;
            self.user_pinned_solo = false;
        } else if (2..=5).contains(&new_len) {
            if !self.user_pinned_solo
                && (prev_len <= 1 || self.mode_preset != RoomModePreset::Pairs5)
            {
                self.mode_preset = RoomModePreset::Pairs5;
            }
            if self.mode_preset != RoomModePreset::Custom10 {
                for m in &mut self.members {
                    m.side = 100;
                }
            }
        }
    }

    fn classify_lobby_diff(&self) -> LobbySyncDiff {
        let lobby = &self.lcu.lobby_members;
        if lobby.len() != self.members.len() {
            return LobbySyncDiff::RosterOrSide;
        }
        let has_both_sides =
            lobby.iter().any(|m| m.side == Some(100)) && lobby.iter().any(|m| m.side == Some(200));
        for (cur, lm) in self.members.iter().zip(lobby.iter()) {
            let Some(cur_lp) = &cur.lcu_player else {
                return LobbySyncDiff::RosterOrSide;
            };
            if !cur_lp.matches(&lm.player) {
                return LobbySyncDiff::RosterOrSide;
            }
            let target_side = if lobby.len() == 10 && has_both_sides {
                lm.side.unwrap_or(100)
            } else {
                100
            };
            if cur.side != target_side {
                return LobbySyncDiff::RosterOrSide;
            }
        }
        let leader_idx = lobby.iter().position(|m| m.leader).unwrap_or(0);
        if leader_idx != self.host_index {
            return LobbySyncDiff::HostOnly(leader_idx);
        }
        LobbySyncDiff::MetadataOnly
    }

    fn refresh_member_metadata_from_lobby(&mut self) {
        for m in &mut self.members {
            if let Some(lp) = &mut m.lcu_player
                && let Some(live_m) = self
                    .lcu
                    .lobby_members
                    .iter()
                    .find(|lm| lm.player.matches(lp))
            {
                if live_m.player.profile_icon_id.is_some() {
                    lp.profile_icon_id = live_m.player.profile_icon_id;
                    m.profile_icon_id = live_m.player.profile_icon_id;
                }
                if live_m.player.label != "未命名" && !live_m.player.label.is_empty() {
                    lp.label = live_m.player.label.clone();
                    m.name = live_m.player.label.clone();
                }
            }
        }
    }

    pub fn load_demo_solo(&mut self) {
        let name = self
            .lcu
            .me_name
            .clone()
            .filter(|s| !s.is_empty() && s != "未命名")
            .unwrap_or_else(|| "阿星".into());
        let icon = self.lcu.me_profile_icon_id.unwrap_or(DEMO_PROFILE_ICONS[0]);
        self.mode_preset = RoomModePreset::Solo;
        self.draw_timing = DrawTiming::BeforeQueue;
        self.is_demo_room = true;
        self.user_pinned_solo = false;
        self.members = vec![RoomMember {
            name,
            side: 100,
            profile_icon_id: Some(icon),
            lcu_player: None,
        }];
        self.host_index = 0;
        self.rebuild_room();
        self.vote_draft_target = Some(0);
        self.vote_draft_factor_text = "1.25".into();
        self.set_toast("已进入 1 人单排体验模式（个人赛）", false);
    }

    pub fn load_demo_5(&mut self) {
        let names = ["阿星", "小林", "大周", "小吴", "阿杰"];
        let first_icon = self.lcu.me_profile_icon_id.unwrap_or(DEMO_PROFILE_ICONS[0]);
        self.mode_preset = RoomModePreset::Pairs5;
        self.draw_timing = DrawTiming::BeforeQueue;
        self.is_demo_room = true;
        self.user_pinned_solo = false;
        self.members = names
            .iter()
            .enumerate()
            .map(|(idx, &name)| RoomMember {
                name: name.into(),
                side: 100,
                profile_icon_id: Some(if idx == 0 {
                    first_icon
                } else {
                    DEMO_PROFILE_ICONS[idx]
                }),
                lcu_player: None,
            })
            .collect();
        self.host_index = 0;
        self.rebuild_room();
        self.vote_draft_target = Some(4);
        self.vote_draft_factor_text = "1.20".into();
        self.set_toast("已载入 5 人演示房间", false);
    }

    pub fn load_demo_5_showcase(&mut self) {
        self.load_demo_5();
        if let Some(room) = &mut self.room
            && let Some(f) = Factor::parse("1.25")
        {
            room.propose(0, 4, f);
            room.vote(1, true);
            room.vote(2, true);
        }
        let boosted_name = self
            .members
            .get(4)
            .map(|m| m.name.as_str())
            .unwrap_or("阿杰");
        self.last_vote_notice =
            format!("投票通过：{boosted_name} 个人系数已更新为 ×1.25（房间内持续有效）");
        self.last_vote_notice_is_success = true;
        self.draw_groups();
        self.fill_mock_damages();
        self.settle_manual();
        self.draw_groups();
        self.toast.clear();
    }

    pub fn load_demo_10(&mut self) {
        let blue = ["蓝·阿星", "蓝·小林", "蓝·大周", "蓝·小吴", "蓝·阿杰"];
        let red = ["红·老陈", "红·阿凯", "红·小唐", "红·九月", "红·北风"];
        let first_icon = self.lcu.me_profile_icon_id.unwrap_or(DEMO_PROFILE_ICONS[0]);
        self.mode_preset = RoomModePreset::Custom10;
        self.draw_timing = DrawTiming::BeforeQueue;
        self.is_demo_room = true;
        self.user_pinned_solo = false;
        self.members = blue
            .iter()
            .enumerate()
            .map(|(i, &name)| RoomMember {
                name: name.into(),
                side: 100,
                profile_icon_id: Some(if i == 0 {
                    first_icon
                } else {
                    DEMO_PROFILE_ICONS[i]
                }),
                lcu_player: None,
            })
            .chain(red.iter().enumerate().map(|(i, &name)| RoomMember {
                name: name.into(),
                side: 200,
                profile_icon_id: Some(DEMO_PROFILE_ICONS[5 + i]),
                lcu_player: None,
            }))
            .collect();
        self.host_index = 0;
        self.rebuild_room();
        self.vote_draft_target = Some(4);
        self.vote_draft_factor_text = "1.25".into();
        self.set_toast("已载入 10 人自定义演示房间", false);
    }

    pub fn sync_from_lcu_lobby(&mut self) -> bool {
        self.sync_from_lcu_lobby_inner(false)
    }

    fn sync_from_lcu_lobby_inner(&mut self, is_auto: bool) -> bool {
        if self.in_game_locked {
            if !is_auto {
                self.set_toast("对局进行中，暂不覆盖当前房间名单", true);
            }
            return false;
        }
        if self.lcu.lobby_members.is_empty() {
            if !is_auto {
                self.set_toast("当前未检测到 LOL 组队大厅成员", true);
            }
            return false;
        }
        let was_live_room = !self.is_demo_room && !self.members.is_empty();
        let prev_len = self.members.len();
        let prev_mode = self.mode_preset;
        let preserved = was_live_room.then(|| self.snapshot_preserved_members());

        let lobby = self.lcu.lobby_members.clone();
        let has_both_sides =
            lobby.iter().any(|m| m.side == Some(100)) && lobby.iter().any(|m| m.side == Some(200));
        let leader_idx = lobby.iter().position(|m| m.leader).unwrap_or(0);
        self.is_demo_room = false;
        self.members = lobby
            .into_iter()
            .map(|m| RoomMember {
                name: m.player.label.clone(),
                side: if has_both_sides {
                    m.side.unwrap_or(100)
                } else {
                    100
                },
                profile_icon_id: m.player.profile_icon_id,
                lcu_player: Some(m.player),
            })
            .collect();
        self.host_index = leader_idx;
        if !was_live_room {
            self.user_pinned_solo = false;
        }
        self.apply_smart_mode_for_members(if was_live_room { prev_len } else { 0 });
        self.rebuild_room_preserving(preserved.as_deref(), was_live_room);
        self.auto_sync_done = true;

        if self.members.len() == 1 {
            self.set_toast(
                format!(
                    "已同步当前召唤师「{}」，已切换个人赛（单人体验）",
                    self.members[0].name
                ),
                false,
            );
        } else if is_auto && prev_len == 1 && self.mode_preset == RoomModePreset::Pairs5 {
            self.set_toast(
                format!(
                    "大厅自动同步（{} 人），已无缝切为多人分组并保留已有系数",
                    self.members.len()
                ),
                false,
            );
        } else if is_auto
            && prev_mode != self.mode_preset
            && self.mode_preset == RoomModePreset::Custom10
        {
            self.set_toast("大厅自动同步（10 人），已切为红蓝双组模式", false);
        } else if is_auto {
            self.set_toast(
                format!(
                    "大厅成员已自动同步（{} 人，系数与战绩已保留）",
                    self.members.len()
                ),
                false,
            );
        } else {
            self.set_toast(
                format!("已从国服大厅同步 {} 名召唤师", self.members.len()),
                false,
            );
        }
        true
    }

    pub fn add_member(&mut self, raw_name: &str, side: u16) -> bool {
        if self.is_rules_locked() {
            self.set_toast("当前规则已锁定，请先解除锁定后再编辑成员", true);
            return false;
        }
        let name: String = raw_name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(24)
            .collect();
        if name.is_empty() {
            self.set_toast("请输入玩家昵称", true);
            return false;
        }
        let max_players = if self.mode_preset == RoomModePreset::Custom10 {
            10
        } else {
            5
        };
        if self.members.len() >= max_players {
            self.set_toast(format!("当前模式最多支持 {max_players} 名玩家"), true);
            return false;
        }
        let actual_side = if self.mode_preset == RoomModePreset::Custom10 {
            if side == 200 { 200 } else { 100 }
        } else {
            100
        };
        let prev_len = self.members.len();
        let preserved = self.snapshot_preserved_members();
        self.members.push(RoomMember {
            name: name.clone(),
            side: actual_side,
            profile_icon_id: None,
            lcu_player: None,
        });
        self.apply_smart_mode_for_members(prev_len);
        self.rebuild_room_preserving(Some(&preserved), true);
        if prev_len == 1 && self.mode_preset == RoomModePreset::Pairs5 {
            self.set_toast(
                format!("已添加「{name}」，自动切为多人分组（已保留系数）"),
                false,
            );
        } else {
            self.set_toast(format!("已添加成员「{name}」"), false);
        }
        true
    }

    pub fn remove_member(&mut self, index: usize) -> bool {
        if self.is_rules_locked() {
            self.set_toast("当前规则已锁定，请先解除锁定后再移除成员", true);
            return false;
        }
        if index >= self.members.len() {
            return false;
        }
        if self.members.len() <= 1 {
            self.set_toast("房间至少需保留 1 名召唤师，无法移除最后一位成员", true);
            return false;
        }
        let prev_len = self.members.len();
        let preserved = self.snapshot_preserved_members();
        let removed = self.members.remove(index);
        if self.host_index == index {
            self.host_index = 0;
        } else if self.host_index > index {
            self.host_index -= 1;
        }
        self.apply_smart_mode_for_members(prev_len);
        self.rebuild_room_preserving(Some(&preserved), true);
        self.set_toast(format!("已移除成员「{}」", removed.name), false);
        true
    }

    pub fn set_host(&mut self, index: usize) -> bool {
        if self.is_rules_locked() {
            self.set_toast("当前规则已锁定，无法更换房主", true);
            return false;
        }
        if index >= self.members.len() {
            return false;
        }
        self.host_index = index;
        if let Some(room) = &mut self.room {
            room.set_host(index);
        }
        self.last_vote_notice.clear();
        self.set_toast(
            format!("已将「{}」设为房主", self.members[index].name),
            false,
        );
        true
    }

    pub fn toggle_member_side(&mut self, index: usize) -> bool {
        if self.is_rules_locked() {
            self.set_toast("当前规则已锁定，换边需先解除锁定", true);
            return false;
        }
        if self.mode_preset != RoomModePreset::Custom10 || index >= self.members.len() {
            return false;
        }
        let new_side = if self.members[index].side == 100 {
            200
        } else {
            100
        };
        self.members[index].side = new_side;
        self.rebuild_room();
        let side_text = if new_side == 100 { "蓝方" } else { "红方" };
        self.set_toast(
            format!(
                "已将「{}」切换至{side_text}（已重置分组）",
                self.members[index].name
            ),
            false,
        );
        true
    }

    pub fn set_mode_preset(&mut self, preset: RoomModePreset) -> bool {
        if self.is_rules_locked() {
            self.set_toast("当前规则已锁定，请先解除锁定后再切换玩法", true);
            return false;
        }
        if self.members.len() == 1 && preset != RoomModePreset::Solo {
            self.set_toast(
                "当前 1 人为单人体验，可在右上角「管理」添加队友或加载 5/10 人演示",
                false,
            );
            return false;
        }
        self.mode_preset = preset;
        self.user_pinned_solo = preset == RoomModePreset::Solo && self.members.len() >= 2;
        let preserved = self.snapshot_preserved_members();
        if preset != RoomModePreset::Custom10 {
            for m in &mut self.members {
                m.side = 100;
            }
            if self.members.len() > 5 && preset == RoomModePreset::Pairs5 {
                self.members.truncate(5);
            }
            self.rebuild_room_preserving(Some(&preserved), true);
        } else if self.members.len() == 10 {
            for (i, m) in self.members.iter_mut().enumerate() {
                m.side = if i < 5 { 100 } else { 200 };
            }
            self.rebuild_room_preserving(Some(&preserved), true);
        }
        self.set_toast(format!("已切换玩法：{}", preset.label()), false);
        true
    }

    pub fn set_draw_timing(&mut self, timing: DrawTiming) -> bool {
        if self.is_rules_locked() {
            self.set_toast("当前规则已锁定，请先解除锁定后再更改抽签时机", true);
            return false;
        }
        self.draw_timing = timing;
        self.set_toast(format!("分组时机已设为：{}", timing.label()), false);
        true
    }

    pub fn toggle_manual_lock(&mut self) -> bool {
        if self.in_game_locked {
            self.set_toast("游戏进行中已自动锁定规则，对局结束后自动解锁", true);
            return false;
        }
        if self.manual_locked || self.has_locked_groups() {
            self.manual_locked = false;
            if let Some(room) = &mut self.room {
                room.cancel_lock();
            }
            self.set_toast("已解除锁定，现在可调整系数、编辑成员或重新抽签", false);
        } else if self.members.len() == 1 && self.mode_preset == RoomModePreset::Solo {
            if !self.draw_groups() {
                return false;
            }
            self.manual_locked = true;
            self.set_toast(
                "已锁定单人个人赛，可前往「结算」录入伤害，或直接单排大乱斗自动结算",
                false,
            );
        } else {
            self.manual_locked = true;
            self.set_toast("已由房主手动锁定当前规则与系数", false);
        }
        true
    }

    pub fn draw_groups(&mut self) -> bool {
        if self.in_game_locked && self.has_locked_groups() {
            self.set_toast("对局已开始，禁止重新抽签", true);
            return false;
        }
        if self.manual_locked && self.has_locked_groups() {
            self.set_toast("当前规则已手动锁定，如需重抽请先解除锁定", true);
            return false;
        }
        if let Err(msg) = self.room_valid_for_mode() {
            self.set_toast(msg, true);
            return false;
        }
        let Some(room) = &mut self.room else {
            self.set_toast("当前房间人数不符合规则，无法分组", true);
            return false;
        };
        if room.locked().is_some() {
            room.cancel_lock();
        }
        let mut game_id = self.next_local_game_id;
        while room.is_finished(game_id) {
            game_id += 1;
        }
        self.next_local_game_id = game_id + 1;

        if room
            .lock(game_id, self.mode_preset.to_rules_mode())
            .is_none()
        {
            self.set_toast("随机分组失败，请检查当前成员与阵营配置", true);
            return false;
        }
        self.damage_inputs = vec![String::new(); self.members.len()];
        self.champion_ids = vec![0; self.members.len()];
        self.champion_labels = vec!["手动录入".into(); self.members.len()];
        if self.members.len() == 1 {
            self.set_toast(
                "已锁定单人个人赛，可前往「结算」录入伤害，或直接单排大乱斗自动结算",
                false,
            );
        } else {
            self.set_toast("已完成随机分组，对局结束后可直接结算", false);
        }
        true
    }

    pub fn select_vote_target(&mut self, index: usize) {
        if index < self.members.len() {
            self.vote_draft_target = Some(index);
            let cur = self.member_factor_hundredths(index);
            let suggested = if cur == 100 { 120 } else { cur };
            self.vote_draft_factor_text = format_factor(suggested);
        }
    }

    pub fn step_draft_factor(&mut self, delta_hundredths: i32) {
        let current = Factor::parse(self.vote_draft_factor_text.trim())
            .map(Factor::hundredths)
            .unwrap_or(100) as i32;
        let next = (current + delta_hundredths).clamp(100, 500) as u16;
        self.vote_draft_factor_text = format_factor(next);
    }

    pub fn set_draft_factor_text(&mut self, text: &str) {
        self.vote_draft_factor_text = text.trim().to_owned();
    }

    pub fn draft_factor_hundredths(&self) -> i32 {
        Factor::parse(self.vote_draft_factor_text.trim())
            .map(|f| i32::from(f.hundredths()))
            .unwrap_or(100)
    }

    pub fn set_draft_factor_hundredths(&mut self, hundredths: i32) {
        let clamped = hundredths.clamp(100, 500) as u16;
        self.vote_draft_factor_text = format_factor(clamped);
    }

    pub fn draft_solo_combined_text(&self) -> String {
        let Some(factor) = Factor::parse(self.vote_draft_factor_text.trim()) else {
            return "请输入 1.00 ~ 5.00 系数".into();
        };
        if self.members.len() <= 1 {
            format!("单人独立计分 · 综合 ×{}", factor.format())
        } else {
            format!(
                "若抽中单人双倍，综合 ×{}",
                format_factor(factor.hundredths() * 2)
            )
        }
    }

    pub fn draft_threshold_preview(&self) -> String {
        let n = self.members.len();
        let Some(target) = self.vote_draft_target.filter(|&i| i < n) else {
            return "请在左侧选择一位玩家以发起系数申请".into();
        };
        let Some(factor) = Factor::parse(self.vote_draft_factor_text.trim()) else {
            return "系数须在 1.00 ~ 5.00 之间，最多保留两位小数".into();
        };
        let Some(vote) = Vote::start(n, self.host_index, target, factor) else {
            return "需 1~5 人或 10 人房间方可发起系数投票".into();
        };
        let target_name = &self.members[target].name;
        if n == 1 {
            return format!(
                "单人体验模式：为「{target_name}」调整至 ×{}，发起后 1/1 直接生效（锁定前可随时修改）",
                factor.format()
            );
        }
        let max_solo = format_factor(factor.hundredths() * 2);
        if target == self.host_index {
            format!(
                "房主为自己（{target_name}）申请 ×{}：全员 {} 人投票，需 ≥ {} 票通过（含房主自动 1 票）；单人位最高 ×{max_solo}",
                factor.format(),
                vote.eligible_count(),
                vote.needed
            )
        } else {
            format!(
                "为「{target_name}」申请 ×{}：受益人回避，{} 人有投票权，需 ≥ {} 票通过（含房主自动 1 票）；单人位最高 ×{max_solo}",
                factor.format(),
                vote.eligible_count(),
                vote.needed
            )
        }
    }

    pub fn start_factor_vote(&mut self) -> bool {
        if self.in_game_locked {
            self.set_toast("游戏已开始，对局锁定期间禁止修改个人系数", true);
            return false;
        }
        if self.manual_locked || self.has_locked_groups() {
            self.set_toast(
                "当前规则或分组已锁定，请先点击「解除锁定」后再调整系数",
                true,
            );
            return false;
        }
        let Some(target) = self.vote_draft_target.filter(|&i| i < self.members.len()) else {
            self.set_toast("请先选择要调整系数的玩家", true);
            return false;
        };
        let Some(factor) = Factor::parse(self.vote_draft_factor_text.trim()) else {
            self.set_toast("系数不合法：仅允许 1.00 ~ 5.00，最多两位小数", true);
            return false;
        };
        let Some(room) = &mut self.room else {
            self.set_toast("当前房间人数未满规则要求，无法发起投票", true);
            return false;
        };
        if room.pending_vote().is_some() {
            self.set_toast("当前已有进行中的投票，请先完成表决", true);
            return false;
        }
        let target_name = self.members[target].name.clone();
        if !room.propose(self.host_index, target, factor) {
            self.set_toast("发起投票失败，请检查当前锁定状态", true);
            return false;
        }
        if room.pending_vote().is_none() {
            // Resolved immediately (e.g., 1-player solo room or 2-player room giving factor to teammate needs 1/1).
            self.last_vote_notice = if self.members.len() == 1 {
                format!(
                    "单人系数已生效：{target_name} 个人系数已更新为 ×{}（1/1 直接通过，房间内持续有效）",
                    factor.format()
                )
            } else {
                format!(
                    "投票直接通过：{target_name} 个人系数已更新为 ×{}（房间内持续有效）",
                    factor.format()
                )
            };
            self.last_vote_notice_is_success = true;
            self.set_toast(self.last_vote_notice.clone(), false);
        } else {
            self.last_vote_notice = format!(
                "已发起投票：为「{target_name}」申请 ×{}，请各成员表决",
                factor.format()
            );
            self.last_vote_notice_is_success = false;
            self.set_toast(
                format!("已发起「{target_name}」×{} 系数投票", factor.format()),
                false,
            );
        }
        true
    }

    pub fn cast_vote(&mut self, voter: usize, yes: bool) -> bool {
        let Some(room) = &mut self.room else {
            return false;
        };
        let Some((target, proposed)) = room.pending_vote().map(|v| (v.target, v.factor)) else {
            return false;
        };
        let target_name = self
            .members
            .get(target)
            .map(|m| m.name.clone())
            .unwrap_or_default();
        if !room.vote(voter, yes) {
            return false;
        }
        if room.pending_vote().is_none() {
            if room.factors()[target] == proposed {
                self.last_vote_notice = format!(
                    "投票通过：{target_name} 个人系数已生效为 ×{}（房间内持续有效，再改需重投）",
                    proposed.format()
                );
                self.last_vote_notice_is_success = true;
                self.set_toast(
                    format!("{target_name} 系数已更新为 ×{}", proposed.format()),
                    false,
                );
            } else {
                self.last_vote_notice = format!(
                    "投票未通过：{target_name} 申请 ×{} 赞成票未达 >2/3 门槛，系数保持不变",
                    proposed.format()
                );
                self.last_vote_notice_is_success = false;
                self.set_toast("本次系数投票未通过", true);
            }
        }
        true
    }

    pub fn pending_vote_view(&self) -> Option<PendingVoteView> {
        let room = self.room.as_ref()?;
        let v = room.pending_vote()?;
        let voters = self
            .members
            .iter()
            .enumerate()
            .map(|(i, m)| VoterRowView {
                seat: i,
                name: m.name.clone(),
                profile_icon_id: m.profile_icon_id,
                is_host: i == self.host_index,
                is_excluded: v.excluded() == Some(i),
                ballot: v.ballots()[i],
            })
            .collect();
        Some(PendingVoteView {
            target_seat: v.target,
            target_name: self
                .members
                .get(v.target)
                .map(|m| m.name.clone())
                .unwrap_or_default(),
            factor_hundredths: v.factor.hundredths(),
            yes_count: v.yes_count(),
            no_count: v.no_count(),
            needed: v.needed,
            eligible: v.eligible_count(),
            voters,
        })
    }

    pub fn member_factor_hundredths(&self, seat: usize) -> u16 {
        self.room
            .as_ref()
            .and_then(|r| r.factors().get(seat))
            .map(|f| f.hundredths())
            .unwrap_or(100)
    }

    pub fn drawn_groups_view(&self) -> Vec<DrawnGroupView> {
        let Some(room) = &self.room else {
            return Vec::new();
        };
        let Some((_, groups)) = room.locked() else {
            return Vec::new();
        };
        self.label_groups(groups)
    }

    fn label_groups(&self, groups: &[Group]) -> Vec<DrawnGroupView> {
        let is_10p = self.mode_preset == RoomModePreset::Custom10 || self.members.len() == 10;
        let is_solo = self.mode_preset == RoomModePreset::Solo;
        let mut side_counters = [0usize; 2];
        let mut out = Vec::with_capacity(groups.len());
        for g in groups {
            let side_slot = if g.side == 200 { 1 } else { 0 };
            let idx = side_counters[side_slot];
            side_counters[side_slot] += 1;
            let letter = (b'A' + (idx as u8).min(25)) as char;
            let group_label = if is_solo {
                let first_name = g
                    .members
                    .first()
                    .and_then(|&s| self.members.get(s))
                    .map(|m| m.name.as_str())
                    .unwrap_or("选手");
                if is_10p {
                    let side_prefix = if g.side == 200 { "红方" } else { "蓝方" };
                    format!("{side_prefix} · {first_name}")
                } else {
                    format!("个人位 · {first_name}")
                }
            } else if is_10p {
                let side_prefix = if g.side == 200 { "红方" } else { "蓝方" };
                format!("{side_prefix} {letter} 组")
            } else {
                format!("{letter} 组")
            };
            let members = g
                .members
                .iter()
                .filter_map(|&seat| {
                    let m = self.members.get(seat)?;
                    Some(DrawnMemberView {
                        seat,
                        name: m.name.clone(),
                        factor_hundredths: self.member_factor_hundredths(seat),
                        is_host: seat == self.host_index,
                        profile_icon_id: m.profile_icon_id,
                    })
                })
                .collect();
            out.push(DrawnGroupView {
                group_label,
                side: g.side,
                multiplier: g.multiplier,
                members,
            });
        }
        out
    }

    pub fn set_damage_input(&mut self, seat: usize, text: &str) {
        if let Some(slot) = self.damage_inputs.get_mut(seat) {
            *slot = text
                .chars()
                .filter(|c| c.is_ascii_digit())
                .take(8)
                .collect();
        }
    }

    pub fn fill_mock_damages(&mut self) -> bool {
        if self.members.is_empty() {
            self.set_toast("当前房间无成员，请先加载演示房间或同步大厅", true);
            return false;
        }
        let samples = [
            64_800u32, 43_200, 78_600, 61_500, 82_400, 53_100, 89_400, 41_900, 77_300, 56_800,
        ];
        let shift = (self.next_round_seq as usize) % samples.len();
        for i in 0..self.members.len() {
            let base = samples[(i + shift) % samples.len()];
            let jitter = (self.next_round_seq * 1373 + i as u32 * 919) % 4200;
            let champ_id = DEMO_CHAMPION_IDS[(i + shift) % DEMO_CHAMPION_IDS.len()];
            self.damage_inputs[i] = (base + jitter).to_string();
            self.champion_ids[i] = champ_id;
            self.champion_labels[i] = champion_label(champ_id);
        }
        self.set_toast(
            "已填入模拟对英雄伤害数据，点击「执行本局结算」查看结果",
            false,
        );
        true
    }

    pub fn settle_manual(&mut self) -> bool {
        if let Err(msg) = self.room_valid_for_mode() {
            self.set_toast(msg, true);
            return false;
        }
        let mut raw = Vec::with_capacity(self.members.len());
        for (i, input) in self.damage_inputs.iter().enumerate() {
            match input.trim().parse::<u32>() {
                Ok(val) => raw.push(val),
                Err(_) => {
                    self.set_toast(
                        format!(
                            "请填写「{}」的有效对英雄伤害（非负整数）",
                            self.members[i].name
                        ),
                        true,
                    );
                    return false;
                }
            }
        }
        if !self.has_locked_groups() {
            let allow_auto_lock = self.draw_timing == DrawTiming::BeforeSettle
                || (self.members.len() == 1 && self.mode_preset == RoomModePreset::Solo);
            if allow_auto_lock {
                if !self.draw_groups() {
                    return false;
                }
                // Preserve typed damages after auto-draw
                for (i, val) in raw.iter().enumerate() {
                    self.damage_inputs[i] = val.to_string();
                }
            } else {
                self.set_toast("尚未完成本局分组，请先点击「随机分组」后再结算", true);
                return false;
            }
        }
        let mode_str = format!("{}｜手动录入", self.mode_preset.label());
        self.finish_settlement(&raw, mode_str, false)
    }

    fn finish_settlement(&mut self, raw: &[u32], mode_label: String, from_lcu: bool) -> bool {
        let Some((game_id, groups_snapshot)) = self
            .room
            .as_ref()
            .and_then(|r| r.locked().map(|(id, g)| (id, g.to_vec())))
        else {
            self.set_toast("当前无待结算的分组", true);
            return false;
        };
        let labels = self.label_groups(&groups_snapshot);
        let factors_snapshot: Vec<u16> = self
            .room
            .as_ref()
            .map(|r| r.factors().iter().map(|f| f.hundredths()).collect())
            .unwrap_or_default();

        let Some(rows) = self.room.as_mut().and_then(|r| r.settle(game_id, raw)) else {
            self.set_toast("结算失败：本局可能已结算过或数据长度不匹配", true);
            return false;
        };

        for (i, &dmg) in raw.iter().enumerate() {
            if let Some(slot) = self.max_raw_per_seat.get_mut(i) {
                *slot = (*slot).max(dmg);
            }
        }

        let record = self.build_match_record(
            game_id,
            mode_label,
            from_lcu,
            &rows,
            &groups_snapshot,
            &labels,
            raw,
            &factors_snapshot,
        );
        self.last_settlement = Some(record.clone());
        self.history.insert(0, record);
        self.manual_locked = false;
        self.in_game_locked = false;
        self.set_toast(
            if from_lcu {
                "已自动采集国服赛后伤害并完成结算"
            } else {
                "本局结算完成，已同步至当晚累计总榜"
            },
            false,
        );
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn build_match_record(
        &mut self,
        game_id: u64,
        mode_label: String,
        from_lcu: bool,
        rows: &[ResultRow],
        original_groups: &[Group],
        original_labels: &[DrawnGroupView],
        raw: &[u32],
        factors_snapshot: &[u16],
    ) -> MatchRecord {
        let round_seq = self.next_round_seq;
        self.next_round_seq += 1;

        let mut rank_by_side = [0usize; 2];
        let mut last_points_by_side = [None::<u64>; 2];
        let mut last_rank_by_side = [0usize; 2];

        let mut group_details = Vec::with_capacity(rows.len());
        let mut winners = Vec::new();

        for row in rows {
            let slot = if row.group.side == 200 { 1 } else { 0 };
            rank_by_side[slot] += 1;
            let rank = if last_points_by_side[slot] == Some(row.points100) {
                last_rank_by_side[slot]
            } else {
                last_points_by_side[slot] = Some(row.points100);
                last_rank_by_side[slot] = rank_by_side[slot];
                rank_by_side[slot]
            };

            let group_label = original_groups
                .iter()
                .position(|g| *g == row.group)
                .and_then(|idx| original_labels.get(idx))
                .map(|v| v.group_label.clone())
                .unwrap_or_else(|| "小组".into());

            if row.winner {
                let member_names: Vec<&str> = row
                    .group
                    .members
                    .iter()
                    .filter_map(|&s| self.members.get(s).map(|m| m.name.as_str()))
                    .collect();
                winners.push(format!(
                    "{group_label}（{} · {}）",
                    member_names.join(" + "),
                    format_points100(row.points100)
                ));
            }

            let members = row
                .group
                .members
                .iter()
                .filter_map(|&seat| {
                    let m = self.members.get(seat)?;
                    let factor_h = *factors_snapshot.get(seat).unwrap_or(&100);
                    let raw_dmg = *raw.get(seat).unwrap_or(&0);
                    let pts =
                        u64::from(raw_dmg) * u64::from(factor_h) * u64::from(row.group.multiplier);
                    Some(MemberSettlementDetail {
                        seat,
                        name: m.name.clone(),
                        side: row.group.side,
                        profile_icon_id: m.profile_icon_id,
                        champion_id: *self.champion_ids.get(seat).unwrap_or(&0),
                        champion_label: self
                            .champion_labels
                            .get(seat)
                            .cloned()
                            .unwrap_or_else(|| "手动录入".into()),
                        raw_damage: raw_dmg,
                        factor_hundredths: factor_h,
                        group_multiplier: row.group.multiplier,
                        points100: pts,
                    })
                })
                .collect();

            group_details.push(GroupSettlementDetail {
                group_label,
                side: row.group.side,
                rank_in_side: rank,
                multiplier: row.group.multiplier,
                points100: row.points100,
                winner: row.winner,
                members,
            });
        }

        MatchRecord {
            round_seq,
            game_id,
            mode_label,
            is_remake: false,
            from_lcu,
            groups: group_details,
            winner_summary: winners.join("  ｜  "),
        }
    }

    pub fn mark_remake(&mut self, from_lcu: bool) -> bool {
        let game_id = self
            .room
            .as_ref()
            .and_then(|r| r.locked().map(|(id, _)| id))
            .unwrap_or(0);
        if game_id > 0
            && let Some(room) = &mut self.room
        {
            room.remake(game_id);
        }
        let round_seq = self.next_round_seq;
        self.next_round_seq += 1;
        let record = MatchRecord {
            round_seq,
            game_id,
            mode_label: format!(
                "{}｜{}",
                self.mode_preset.label(),
                if from_lcu {
                    "LCU自动识别"
                } else {
                    "房主判定"
                }
            ),
            is_remake: true,
            from_lcu,
            groups: Vec::new(),
            winner_summary: "本局重开作废（不计场次与胜场，房间系数保留）".into(),
        };
        self.last_settlement = Some(record.clone());
        self.history.insert(0, record);
        self.manual_locked = false;
        self.in_game_locked = false;
        self.set_toast("本局已判定重开作废，已通过的房间系数完整保留", false);
        true
    }

    pub fn handle_lcu_event(&mut self, event: LcuEvent) {
        match event {
            LcuEvent::AvatarLoaded { key, avatar } => {
                self.avatars.insert(key, avatar);
            }
            LcuEvent::ProfileBackdropLoaded { skin_id, backdrop } => {
                self.profile_backdrop_skin_id = Some(skin_id);
                self.profile_backdrop_skin_name = backdrop.skin_name;
            }
            LcuEvent::Snapshot(snap) => {
                let prev_phase = self.lcu.phase_raw.clone();
                self.lcu = snap;

                if self.is_demo_room
                    && let Some(my_icon) = self.lcu.me_profile_icon_id
                    && let Some(first) = self.members.first_mut()
                {
                    first.profile_icon_id = Some(my_icon);
                    if let Some(rec) = &mut self.last_settlement {
                        for g in &mut rec.groups {
                            for m in &mut g.members {
                                if m.seat == 0 {
                                    m.profile_icon_id = Some(my_icon);
                                }
                            }
                        }
                    }
                }

                if !self.is_demo_room && !self.lcu.lobby_members.is_empty() {
                    if !self.is_rules_locked() {
                        match self.classify_lobby_diff() {
                            LobbySyncDiff::RosterOrSide => {
                                self.sync_from_lcu_lobby_inner(true);
                            }
                            LobbySyncDiff::HostOnly(new_leader_idx) => {
                                self.refresh_member_metadata_from_lobby();
                                self.host_index = new_leader_idx;
                                if let Some(room) = &mut self.room {
                                    room.set_host(new_leader_idx);
                                }
                                self.auto_sync_done = true;
                                if let Some(host_member) = self.members.get(new_leader_idx) {
                                    self.set_toast(
                                        format!("大厅房主已自动同步为「{}」", host_member.name),
                                        false,
                                    );
                                }
                            }
                            LobbySyncDiff::MetadataOnly => {
                                self.refresh_member_metadata_from_lobby();
                                self.auto_sync_done = true;
                            }
                        }
                    } else {
                        self.refresh_member_metadata_from_lobby();
                    }
                }

                let phase = self.lcu.phase_raw.clone();
                if phase == "ChampSelect"
                    && prev_phase != "ChampSelect"
                    && self.draw_timing == DrawTiming::ChampSelect
                    && !self.has_locked_groups()
                    && self.room_valid_for_mode().is_ok()
                {
                    self.draw_groups();
                }

                if matches!(phase.as_str(), "InProgress" | "Reconnect") {
                    self.in_game_locked = true;
                    if let Some(gid) = self.lcu.active_game_id
                        && let Some(room) = &mut self.room
                    {
                        if room.locked().is_some() {
                            room.bind_locked_game_id(gid);
                        } else if !matches!(
                            self.draw_timing,
                            DrawTiming::BeforeSettle | DrawTiming::Manual
                        ) && !room.is_finished(gid)
                        {
                            let _ = room.lock(gid, self.mode_preset.to_rules_mode());
                        }
                    }
                } else if matches!(phase.as_str(), "Lobby" | "None") && !self.has_locked_groups() {
                    self.in_game_locked = false;
                }
            }
            LcuEvent::MatchOutcome {
                game_id,
                mode_label,
                party,
                outcome,
            } => {
                if game_id == 0 || !self.settled_lcu_games.insert(game_id) {
                    return;
                }
                if self.room.as_ref().is_some_and(|r| r.is_finished(game_id)) {
                    return;
                }
                match outcome {
                    Outcome::Remake => {
                        if let Some(room) = &mut self.room
                            && room.locked().is_some()
                        {
                            room.bind_locked_game_id(game_id);
                        }
                        self.mark_remake(true);
                    }
                    Outcome::Scores(damages) => {
                        if self.members.is_empty() || self.room_valid_for_mode().is_err() {
                            self.set_toast(
                                format!(
                                    "已采集对局伤害（{} 人），但当前房间名单未就绪",
                                    damages.len()
                                ),
                                false,
                            );
                            self.in_game_locked = false;
                            return;
                        }
                        let mut matched_raw = vec![None::<(u32, u64)>; self.members.len()];
                        for (p, d) in party.iter().zip(damages.iter()) {
                            let seat = self
                                .members
                                .iter()
                                .position(|m| m.lcu_player.as_ref().is_some_and(|lp| lp.matches(p)))
                                .or_else(|| self.members.iter().position(|m| m.name == p.label));
                            if let Some(idx) = seat {
                                matched_raw[idx] = Some((d.amount, d.champion));
                            }
                        }
                        if matched_raw.iter().all(Option::is_some) {
                            let raw: Vec<u32> =
                                matched_raw.iter().map(|x| x.unwrap_or((0, 0)).0).collect();
                            for (i, pair) in matched_raw.iter().enumerate() {
                                if let Some((amt, champ)) = pair {
                                    self.damage_inputs[i] = amt.to_string();
                                    self.champion_ids[i] = *champ;
                                    self.champion_labels[i] = champion_label(*champ);
                                }
                            }
                            if let Some(room) = &mut self.room {
                                if room.locked().is_some() {
                                    room.bind_locked_game_id(game_id);
                                } else {
                                    let _ = room.lock(game_id, self.mode_preset.to_rules_mode());
                                }
                            }
                            let label = format!("{}｜{}", self.mode_preset.label(), mode_label);
                            self.finish_settlement(&raw, label, true);
                        } else {
                            self.in_game_locked = false;
                            self.set_toast(
                                "已采集到实局伤害数据，但人数或名单与当前房间不完全一致，未覆盖房间数据",
                                false,
                            );
                        }
                    }
                }
            }
        }
    }

    pub fn session_leaderboard(&self) -> Vec<SessionPlayerStat> {
        let Some(room) = &self.room else {
            return Vec::new();
        };
        let mut list: Vec<SessionPlayerStat> = self
            .members
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let s = &room.stats()[i];
                let win_rate_pct = if s.games == 0 {
                    0.0
                } else {
                    (s.wins as f64) * 100.0 / (s.games as f64)
                };
                let avg_raw = if s.games == 0 {
                    0.0
                } else {
                    (s.raw as f64) / (s.games as f64)
                };
                SessionPlayerStat {
                    seat: i,
                    name: m.name.clone(),
                    side: m.side,
                    profile_icon_id: m.profile_icon_id,
                    is_host: i == self.host_index,
                    factor_hundredths: room.factors()[i].hundredths(),
                    games: s.games,
                    wins: s.wins,
                    win_rate_pct,
                    total_raw: s.raw,
                    avg_raw,
                    max_raw: *self.max_raw_per_seat.get(i).unwrap_or(&0),
                    total_points100: s.points100,
                }
            })
            .collect();
        list.sort_by(|a, b| {
            b.wins
                .cmp(&a.wins)
                .then_with(|| b.total_raw.cmp(&a.total_raw))
                .then_with(|| a.seat.cmp(&b.seat))
        });
        list
    }

    pub fn valid_game_count(&self) -> usize {
        self.history.iter().filter(|h| !h.is_remake).count()
    }

    pub fn remake_count(&self) -> usize {
        self.history.iter().filter(|h| h.is_remake).count()
    }

    pub fn reset_session(&mut self) {
        if self.in_game_locked {
            self.set_toast("对局进行中，暂不允许重置当晚数据", true);
            return;
        }
        self.rebuild_room();
        self.set_toast("已重置当晚全部对局记录与系数", false);
    }

    pub fn format_match_summary(&self) -> Option<String> {
        let rec = self.last_settlement.as_ref()?;
        let mut out = String::new();
        out.push_str(&format!("【大乱斗伤害局 · 第 {} 局结算】\n", rec.round_seq));
        out.push_str(&format!("模式：{}\n", rec.mode_label));
        if rec.is_remake {
            out.push_str("结果：本局重开作废（不计场次与胜场，房间系数已保留）\n");
            return Some(out);
        }
        out.push_str("────────────────────────\n");
        for g in &rec.groups {
            let crown = if g.winner { "🏆 " } else { "" };
            let mult_tag = if g.multiplier > 1 {
                format!("（单人 ×{}）", g.multiplier)
            } else {
                String::new()
            };
            out.push_str(&format!(
                "{}{} · {}{} ｜ 计分 {}\n",
                crown,
                rank_label(g.rank_in_side),
                g.group_label,
                mult_tag,
                format_points100(g.points100)
            ));
            for m in &g.members {
                let champ = if m.champion_label.is_empty() || m.champion_label == "手动录入" {
                    String::new()
                } else {
                    format!(" [{}]", m.champion_label)
                };
                out.push_str(&format!(
                    "   · {}{}：{} × {} × {} = {}\n",
                    m.name,
                    champ,
                    format_int_commas(u64::from(m.raw_damage)),
                    format_factor(m.factor_hundredths),
                    m.group_multiplier,
                    format_points100(m.points100)
                ));
            }
        }
        Some(out)
    }

    pub fn format_session_summary(&self) -> Option<String> {
        let board = self.session_leaderboard();
        if board.is_empty() {
            return None;
        }
        let mut out = String::new();
        out.push_str(&format!(
            "【大乱斗伤害局 · 当晚总榜（有效 {} 局 / 重开 {} 局）】\n",
            self.valid_game_count(),
            self.remake_count()
        ));
        out.push_str("────────────────────────\n");
        for (idx, p) in board.iter().enumerate() {
            out.push_str(&format!(
                "{}. {}（系数 ×{}）｜ {}胜/{}局（{:.0}%）｜ 累计 {} ｜ 场均 {} ｜ 最高 {}\n",
                idx + 1,
                p.name,
                format_factor(p.factor_hundredths),
                p.wins,
                p.games,
                p.win_rate_pct,
                format_int_commas(p.total_raw),
                format_int_commas(p.avg_raw.round() as u64),
                format_int_commas(u64::from(p.max_raw)),
            ));
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Damage;
    use serde_json::json;

    #[test]
    fn demo_5_vote_draw_settle_and_remake() {
        let mut ctrl = AppController::new();
        ctrl.load_demo_5();
        assert_eq!(ctrl.members.len(), 5);
        assert!(ctrl.room_valid_for_mode().is_ok());

        // Propose factor 1.25 for seat 4 (not host): 5-player needs 3/4, host auto-yes (1)
        ctrl.select_vote_target(4);
        ctrl.set_draft_factor_text("1.25");
        assert!(ctrl.start_factor_vote());
        let pv = ctrl.pending_vote_view().unwrap();
        assert_eq!(pv.needed, 3);
        assert_eq!(pv.eligible, 4);
        assert_eq!(pv.yes_count, 1);

        // Seat 4 is excluded beneficiary
        assert!(!ctrl.cast_vote(4, true));
        assert!(ctrl.cast_vote(1, true));
        assert!(ctrl.pending_vote_view().is_some());
        assert!(ctrl.cast_vote(2, true));
        // Reaches 3/4 -> auto-approved and persistent
        assert!(ctrl.pending_vote_view().is_none());
        assert_eq!(ctrl.member_factor_hundredths(4), 125);

        // Propose invalid factor < 1.00 or > 5.00 rejected
        ctrl.select_vote_target(0);
        ctrl.set_draft_factor_text("0.99");
        assert!(!ctrl.start_factor_vote());
        ctrl.set_draft_factor_text("5.01");
        assert!(!ctrl.start_factor_vote());

        // Propose for host (seat 0): needs 4/5
        ctrl.set_draft_factor_text("5.00");
        assert!(ctrl.start_factor_vote());
        assert_eq!(ctrl.pending_vote_view().unwrap().needed, 4);
        assert!(ctrl.cast_vote(1, false));
        assert!(ctrl.cast_vote(2, false));
        // Only 3 remaining possible -> rejected immediately
        assert!(ctrl.pending_vote_view().is_none());
        assert_eq!(ctrl.member_factor_hundredths(0), 100);

        // Draw groups & settle round 1
        assert!(ctrl.draw_groups());
        assert_eq!(ctrl.drawn_groups_view().len(), 3);
        assert_eq!(
            ctrl.drawn_groups_view()
                .iter()
                .filter(|g| g.multiplier == 2)
                .count(),
            1
        );
        // While locked, proposing factor is blocked
        assert!(!ctrl.start_factor_vote());

        assert!(ctrl.fill_mock_damages());
        assert!(ctrl.settle_manual());
        assert_eq!(ctrl.valid_game_count(), 1);
        assert!(ctrl.format_match_summary().unwrap().contains("第 1 局结算"));
        assert!(ctrl.format_session_summary().unwrap().contains("有效 1 局"));

        // Remake round 2: should not increment games/wins and must preserve factor 1.25
        assert!(ctrl.draw_groups());
        assert!(ctrl.mark_remake(false));
        assert_eq!(ctrl.valid_game_count(), 1);
        assert_eq!(ctrl.remake_count(), 1);
        assert_eq!(ctrl.member_factor_hundredths(4), 125);
        assert!(ctrl.session_leaderboard().iter().all(|s| s.games == 1));
    }

    #[test]
    fn demo_10_split_sides_and_thresholds() {
        let mut ctrl = AppController::new();
        ctrl.load_demo_10();
        assert_eq!(ctrl.members.len(), 10);
        assert_eq!(ctrl.mode_preset, RoomModePreset::Custom10);

        // 10p other needs 7/9; host needs 7/10
        ctrl.select_vote_target(5);
        ctrl.set_draft_factor_text("1.50");
        assert!(ctrl.start_factor_vote());
        let pv = ctrl.pending_vote_view().unwrap();
        assert_eq!((pv.needed, pv.eligible), (7, 9));
        for seat in [1, 2, 3, 4, 6, 7] {
            assert!(ctrl.cast_vote(seat, true));
        }
        assert!(ctrl.pending_vote_view().is_none());
        assert_eq!(ctrl.member_factor_hundredths(5), 150);

        assert!(ctrl.draw_groups());
        let groups = ctrl.drawn_groups_view();
        assert_eq!(groups.len(), 6);
        assert_eq!(groups.iter().filter(|g| g.side == 100).count(), 3);
        assert_eq!(groups.iter().filter(|g| g.side == 200).count(), 3);
        assert_eq!(groups.iter().filter(|g| g.multiplier == 2).count(), 2);

        assert!(ctrl.fill_mock_damages());
        assert!(ctrl.settle_manual());
        let rec = ctrl.last_settlement.as_ref().unwrap();
        assert_eq!(
            rec.groups
                .iter()
                .filter(|g| g.winner && g.side == 100)
                .count(),
            1
        );
        assert_eq!(
            rec.groups
                .iter()
                .filter(|g| g.winner && g.side == 200)
                .count(),
            1
        );
    }

    #[test]
    fn lcu_auto_settlement_deduplicates_and_handles_remake() {
        let mut ctrl = AppController::new();
        let p1 =
            Player::read(&json!({"summonerId": 1, "gameName": "甲", "isLeader": true})).unwrap();
        let p2 = Player::read(&json!({"summonerId": 2, "gameName": "乙"})).unwrap();
        let p3 = Player::read(&json!({"summonerId": 3, "gameName": "丙"})).unwrap();
        ctrl.members = vec![
            RoomMember {
                name: "甲".into(),
                side: 100,
                profile_icon_id: Some(588),
                lcu_player: Some(p1.clone()),
            },
            RoomMember {
                name: "乙".into(),
                side: 100,
                profile_icon_id: Some(685),
                lcu_player: Some(p2.clone()),
            },
            RoomMember {
                name: "丙".into(),
                side: 100,
                profile_icon_id: Some(744),
                lcu_player: Some(p3.clone()),
            },
        ];
        ctrl.rebuild_room();
        assert!(ctrl.draw_groups());

        let evt = LcuEvent::MatchOutcome {
            game_id: 9001,
            mode_label: "海克斯大乱斗".into(),
            party: vec![p1.clone(), p2.clone(), p3.clone()],
            outcome: Outcome::Scores(vec![
                Damage {
                    side: 100,
                    amount: 50_000,
                    champion: 222,
                },
                Damage {
                    side: 100,
                    amount: 60_000,
                    champion: 99,
                },
                Damage {
                    side: 100,
                    amount: 45_000,
                    champion: 81,
                },
            ]),
        };
        ctrl.handle_lcu_event(evt.clone());
        assert_eq!(ctrl.valid_game_count(), 1);
        // Duplicate delivery for same game_id must be ignored!
        ctrl.handle_lcu_event(evt);
        assert_eq!(ctrl.valid_game_count(), 1);

        // Remake event for a new game_id records remake and keeps valid_game_count = 1
        ctrl.handle_lcu_event(LcuEvent::MatchOutcome {
            game_id: 9002,
            mode_label: "海克斯大乱斗".into(),
            party: vec![p1, p2, p3],
            outcome: Outcome::Remake,
        });
        assert_eq!(ctrl.valid_game_count(), 1);
        assert_eq!(ctrl.remake_count(), 1);
    }

    #[test]
    fn host_change_lock_and_side_swap_rules() {
        let mut ctrl = AppController::new();
        ctrl.load_demo_5();
        // Approve factor 1.50 for seat 3
        ctrl.select_vote_target(3);
        ctrl.set_draft_factor_text("1.50");
        assert!(ctrl.start_factor_vote());
        assert!(ctrl.cast_vote(1, true));
        assert!(ctrl.cast_vote(2, true));
        assert_eq!(ctrl.member_factor_hundredths(3), 150);

        // Start a pending vote then change host -> pending vote cancelled, approved factor preserved
        ctrl.select_vote_target(2);
        ctrl.set_draft_factor_text("1.20");
        assert!(ctrl.start_factor_vote());
        assert!(ctrl.pending_vote_view().is_some());
        assert!(ctrl.set_host(1));
        assert!(ctrl.pending_vote_view().is_none());
        assert_eq!(ctrl.member_factor_hundredths(3), 150);

        // Manual lock blocks proposals, unlock restores editing
        assert!(ctrl.toggle_manual_lock());
        assert!(ctrl.is_rules_locked());
        assert!(!ctrl.start_factor_vote());
        assert!(ctrl.toggle_manual_lock());
        assert!(!ctrl.is_rules_locked());

        // In-game snapshot auto-locks and prevents manual unlock
        let snap = LcuSnapshot {
            phase_raw: "InProgress".into(),
            active_game_id: Some(8888),
            ..LcuSnapshot::default()
        };
        ctrl.handle_lcu_event(LcuEvent::Snapshot(snap));
        assert!(ctrl.in_game_locked);
        assert!(!ctrl.toggle_manual_lock());
    }

    #[test]
    fn formatting_helpers_match_expected_strings() {
        assert_eq!(format_int_commas(0), "0");
        assert_eq!(format_int_commas(999), "999");
        assert_eq!(format_int_commas(76_000), "76,000");
        assert_eq!(format_int_commas(1_234_567), "1,234,567");
        assert_eq!(format_points100(15_200_025), "152,000.25");
        assert_eq!(format_factor(125), "1.25");
        assert_eq!(avatar_initial("蓝·阿星"), "阿");
        assert_eq!(avatar_initial("faker"), "F");
        assert_eq!(avatar_initial(" "), "?");
    }

    #[test]
    fn avatar_keys_and_kpi_summaries_work() {
        use crate::avatar::DecodedAvatar;

        let mut ctrl = AppController::new();
        ctrl.load_demo_5_showcase();
        let keys = ctrl.required_avatar_keys();
        assert!(keys.iter().any(|k| matches!(k, AvatarKey::Summoner(_))));
        assert!(keys.iter().any(|k| matches!(k, AvatarKey::Champion(_))));

        let first_key = keys[0];
        ctrl.handle_lcu_event(LcuEvent::AvatarLoaded {
            key: first_key,
            avatar: DecodedAvatar {
                width: 48,
                height: 48,
                source_width: 128,
                source_height: 128,
                rgba: vec![255; 48 * 48 * 4],
            },
        });
        assert!(ctrl.avatars.contains(first_key));
        assert!(!ctrl.required_avatar_keys().contains(&first_key));

        let (leader, leader_sub) = ctrl.top_win_leader();
        assert_ne!(leader, "—");
        assert!(leader_sub.contains("胜"));
        let (max_dmg, max_sub) = ctrl.top_single_game_damage();
        assert_ne!(max_dmg, "—");
        assert!(max_sub.contains("单局纪录"));
    }

    #[test]
    fn solo_one_player_lcu_sync_vote_lock_settle_and_stats() {
        use crate::lcu_service::LcuLobbyMember;

        let mut ctrl = AppController::new();
        let solo_player = Player::read(&json!({
            "summonerId": 1001,
            "puuid": "solo-puuid-abc",
            "gameName": "单排体验官",
            "summonerIconId": 7314,
            "isLeader": true
        }))
        .unwrap();

        ctrl.lcu = LcuSnapshot {
            connection: LcuConnectionState::Connected(crate::lcu::Source::ProcessCmdline),
            phase_raw: "Lobby".into(),
            phase_label: "组队大厅".into(),
            mode_label: "海克斯大乱斗".into(),
            queue_id: 2400,
            lobby_count: 1,
            lobby_members: vec![LcuLobbyMember {
                player: solo_player.clone(),
                leader: true,
                side: None,
                role_label: "房主 (isLeader)".into(),
            }],
            me_name: Some("单排体验官".into()),
            me_profile_icon_id: Some(7314),
            ..LcuSnapshot::default()
        };

        // Sync 1-player LCU lobby succeeds without error and auto-switches to Solo
        assert!(ctrl.sync_from_lcu_lobby());
        assert!(!ctrl.toast_is_error);
        assert_eq!(ctrl.members.len(), 1);
        assert_eq!(ctrl.mode_preset, RoomModePreset::Solo);
        assert_eq!(ctrl.members[0].name, "单排体验官");
        assert_eq!(ctrl.members[0].profile_icon_id, Some(7314));
        assert_eq!(ctrl.host_index, 0);
        assert!(ctrl.room_valid_for_mode().is_ok());

        // Clicking 2+2+1 or Custom10 while 1 player shows gentle guidance and preserves state
        assert!(!ctrl.set_mode_preset(RoomModePreset::Pairs5));
        assert!(!ctrl.toast_is_error);
        assert_eq!(ctrl.mode_preset, RoomModePreset::Solo);
        assert!(!ctrl.set_mode_preset(RoomModePreset::Custom10));
        assert_eq!(ctrl.mode_preset, RoomModePreset::Solo);

        // Cannot remove the last remaining member
        assert!(!ctrl.remove_member(0));
        assert!(ctrl.toast_is_error);
        assert_eq!(ctrl.members.len(), 1);

        // 1-player factor adjustment approves immediately (1/1)
        ctrl.select_vote_target(0);
        ctrl.set_draft_factor_text("1.50");
        assert!(ctrl.start_factor_vote());
        assert!(ctrl.pending_vote_view().is_none());
        assert_eq!(ctrl.member_factor_hundredths(0), 150);
        assert!(ctrl.last_vote_notice_is_success);

        // Range validation still enforced
        ctrl.set_draft_factor_text("5.50");
        assert!(!ctrl.start_factor_vote());
        assert_eq!(ctrl.member_factor_hundredths(0), 150);

        // Lock 1-player solo match: 1 group x1, factor locked during match
        assert!(ctrl.draw_groups());
        let groups = ctrl.drawn_groups_view();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].multiplier, 1);
        assert_eq!(groups[0].members.len(), 1);
        ctrl.set_draft_factor_text("2.00");
        assert!(!ctrl.start_factor_vote());

        // Settle manual damage round 1: 50_000 * 1.50 * 1 = 75_000.00
        ctrl.set_damage_input(0, "50000");
        assert!(ctrl.settle_manual());
        assert_eq!(ctrl.valid_game_count(), 1);
        let rec = ctrl.last_settlement.as_ref().unwrap();
        assert_eq!(rec.groups.len(), 1);
        assert_eq!(rec.groups[0].points100, 7_500_000);
        assert!(rec.groups[0].winner);

        // LCU auto-settlement round 2 with real champion id + deduplication
        let evt = LcuEvent::MatchOutcome {
            game_id: 77701,
            mode_label: "海克斯大乱斗".into(),
            party: vec![solo_player],
            outcome: Outcome::Scores(vec![Damage {
                side: 200,
                amount: 70_000,
                champion: 222,
            }]),
        };
        ctrl.handle_lcu_event(evt.clone());
        assert_eq!(ctrl.valid_game_count(), 2);
        ctrl.handle_lcu_event(evt);
        assert_eq!(ctrl.valid_game_count(), 2);

        // Verify cumulative leaderboard stats (no divide-by-zero, accurate totals/avg/max)
        let board = ctrl.session_leaderboard();
        assert_eq!(board.len(), 1);
        assert_eq!(board[0].games, 2);
        assert_eq!(board[0].wins, 2);
        assert_eq!(board[0].total_raw, 120_000);
        assert_eq!(board[0].max_raw, 70_000);
        assert!((board[0].avg_raw - 60_000.0).abs() < 0.01);
        assert!((board[0].win_rate_pct - 100.0).abs() < 0.01);
    }

    #[test]
    fn solo_mode_guards_pairs_error_and_member_removal_boundary() {
        let mut ctrl = AppController::new();
        assert!(ctrl.add_member("甲", 100));
        assert_eq!(ctrl.mode_preset, RoomModePreset::Solo);
        assert!(ctrl.add_member("乙", 100));
        assert!(ctrl.set_mode_preset(RoomModePreset::Pairs5));
        assert!(ctrl.room_valid_for_mode().is_ok());

        // Removing down to 1 member succeeds and switches to Solo; removing last 1 fails
        assert!(ctrl.remove_member(1));
        assert_eq!(ctrl.members.len(), 1);
        assert_eq!(ctrl.mode_preset, RoomModePreset::Solo);
        assert!(!ctrl.remove_member(0));
        assert_eq!(ctrl.members.len(), 1);

        // Explicitly forcing Pairs5 on a 1-player room yields clear Chinese error
        ctrl.mode_preset = RoomModePreset::Pairs5;
        assert_eq!(
            ctrl.room_valid_for_mode(),
            Err("分组模式至少需要 2 人，当前 1 人请使用个人赛")
        );
        assert!(!ctrl.draw_groups());
        assert_eq!(ctrl.toast, "分组模式至少需要 2 人，当前 1 人请使用个人赛");
    }

    #[test]
    fn auto_sync_lobby_join_leave_host_preserves_factors_and_stats() {
        use crate::lcu_service::LcuLobbyMember;

        let mut ctrl = AppController::new();
        let make_player = |id: u64, puuid: &str, name: &str, icon: u64, leader: bool| {
            Player::read(&json!({
                "summonerId": id,
                "puuid": puuid,
                "gameName": name,
                "summonerIconId": icon,
                "isLeader": leader
            }))
            .unwrap()
        };
        let p1 = make_player(1, "p-1", "阿星", 7314, true);
        let p2 = make_player(2, "p-2", "小林", 502, false);
        let p3 = make_player(3, "p-3", "大周", 588, false);

        let make_snap = |members: Vec<(Player, bool, Option<u16>)>| LcuSnapshot {
            connection: LcuConnectionState::Connected(crate::lcu::Source::ProcessCmdline),
            phase_raw: "Lobby".into(),
            phase_label: "组队大厅".into(),
            mode_label: "海克斯大乱斗".into(),
            queue_id: 2400,
            lobby_count: members.len(),
            lobby_members: members
                .into_iter()
                .map(|(player, leader, side)| LcuLobbyMember {
                    player,
                    leader,
                    side,
                    role_label: if leader {
                        "房主".into()
                    } else {
                        "成员".into()
                    },
                })
                .collect(),
            me_name: Some("阿星".into()),
            me_profile_icon_id: Some(7314),
            ..LcuSnapshot::default()
        };

        // 1. Start with 1 player in lobby -> auto-syncs to Solo
        ctrl.handle_lcu_event(LcuEvent::Snapshot(make_snap(vec![(
            p1.clone(),
            true,
            None,
        )])));
        assert_eq!(ctrl.members.len(), 1);
        assert_eq!(ctrl.mode_preset, RoomModePreset::Solo);
        assert_eq!(ctrl.topbar_status_text(), "海克斯大乱斗 · 自动同步（1 人）");

        // Approve factor 1.50 for p1 and settle 1 solo game so stats exist
        ctrl.select_vote_target(0);
        ctrl.set_draft_factor_text("1.50");
        assert!(ctrl.start_factor_vote());
        assert_eq!(ctrl.member_factor_hundredths(0), 150);
        assert!(ctrl.draw_groups());
        ctrl.set_damage_input(0, "40000");
        assert!(ctrl.settle_manual());
        assert_eq!(ctrl.valid_game_count(), 1);

        // 2. Friend joins lobby (1 -> 2 players) -> auto-syncs without clicking sync, switches to Pairs5, preserves p1 factor 1.50 AND stats!
        ctrl.handle_lcu_event(LcuEvent::Snapshot(make_snap(vec![
            (p1.clone(), true, None),
            (p2.clone(), false, None),
        ])));
        assert_eq!(ctrl.members.len(), 2);
        assert_eq!(ctrl.mode_preset, RoomModePreset::Pairs5);
        assert_eq!(ctrl.member_factor_hundredths(0), 150);
        assert_eq!(ctrl.member_factor_hundredths(1), 100);
        assert_eq!(ctrl.valid_game_count(), 1);
        assert_eq!(
            ctrl.session_leaderboard()
                .iter()
                .find(|s| s.name == "阿星")
                .unwrap()
                .games,
            1
        );
        assert_eq!(ctrl.topbar_status_text(), "海克斯大乱斗 · 自动同步（2 人）");

        // 3. User manually pins Solo while >=2 players -> 3rd player joining must NOT override Solo!
        assert!(ctrl.set_mode_preset(RoomModePreset::Solo));
        assert!(ctrl.user_pinned_solo);
        ctrl.handle_lcu_event(LcuEvent::Snapshot(make_snap(vec![
            (p1.clone(), true, None),
            (p2.clone(), false, None),
            (p3.clone(), false, None),
        ])));
        assert_eq!(ctrl.members.len(), 3);
        assert_eq!(ctrl.mode_preset, RoomModePreset::Solo);
        assert!(ctrl.user_pinned_solo);
        assert_eq!(ctrl.member_factor_hundredths(0), 150);

        // 4. Host transfers to p2 -> auto-syncs host_index without wiping factors or history
        ctrl.handle_lcu_event(LcuEvent::Snapshot(make_snap(vec![
            (p1.clone(), false, None),
            (p2.clone(), true, None),
            (p3.clone(), false, None),
        ])));
        assert_eq!(ctrl.host_index, 1);
        assert_eq!(ctrl.member_factor_hundredths(0), 150);

        // 5. Others leave back to 1 player -> resets user_pinned_solo and switches to Solo;
        //    then p2 rejoins -> auto-switches to Pairs5 again!
        ctrl.handle_lcu_event(LcuEvent::Snapshot(make_snap(vec![(
            p1.clone(),
            true,
            None,
        )])));
        assert_eq!(ctrl.members.len(), 1);
        assert_eq!(ctrl.mode_preset, RoomModePreset::Solo);
        assert!(!ctrl.user_pinned_solo);
        assert_eq!(ctrl.member_factor_hundredths(0), 150);

        ctrl.handle_lcu_event(LcuEvent::Snapshot(make_snap(vec![
            (p1.clone(), true, None),
            (p2.clone(), false, None),
        ])));
        assert_eq!(ctrl.members.len(), 2);
        assert_eq!(ctrl.mode_preset, RoomModePreset::Pairs5);
        assert_eq!(ctrl.member_factor_hundredths(0), 150);

        // 6. 10-player custom lobby (5 blue + 5 red) -> auto-switches to Custom10
        let mut ten = Vec::new();
        for i in 1..=10u64 {
            let p = make_player(i, &format!("p-{i}"), &format!("玩家{i}"), 500 + i, i == 1);
            let side = if i <= 5 { Some(100) } else { Some(200) };
            ten.push((p, i == 1, side));
        }
        ctrl.handle_lcu_event(LcuEvent::Snapshot(make_snap(ten)));
        assert_eq!(ctrl.members.len(), 10);
        assert_eq!(ctrl.mode_preset, RoomModePreset::Custom10);
        assert_eq!(ctrl.member_factor_hundredths(0), 150);
    }
}
