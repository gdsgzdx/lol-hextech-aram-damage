#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use aram_probe::{
    app_state::{
        AppController, DrawTiming, DrawnGroupView, RoomModePreset, avatar_initial, format_factor,
        format_int_commas, format_points100, rank_label,
    },
    avatar::{AvatarKey, DecodedAvatar, DecodedBackdrop, generate_app_icon_rgba},
    clipboard,
    lcu_service::{LcuConnectionState, LcuEvent, LcuHandle, spawn_background_poller},
};
use slint::{Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

slint::include_modules!();

#[cfg(windows)]
fn apply_titlebar_theme(dark: bool) {
    use std::{ffi::c_void, mem::size_of};

    type Hwnd = isize;
    type Bool = i32;
    type Dword = u32;
    type Hresult = i32;
    type Lparam = isize;
    type EnumProc = unsafe extern "system" fn(Hwnd, Lparam) -> Bool;

    const DWMWA_USE_IMMERSIVE_DARK_MODE: Dword = 20;
    const DWMWA_CAPTION_COLOR: Dword = 35;
    const DWMWA_TEXT_COLOR: Dword = 36;
    // COLORREF is 0x00BBGGRR:
    // Dark:  #262624 (Claude warm charcoal) -> 0x0024_2626, text #F2F0EA -> 0x00EA_F0F2
    // Light: #FAF9F5 (Claude warm parchment) -> 0x00F5_F9FA, text #1A1918 -> 0x0018_191A
    const DARK_CAPTION_BGR: Dword = 0x0024_2626;
    const DARK_TEXT_BGR: Dword = 0x00EA_F0F2;
    const LIGHT_CAPTION_BGR: Dword = 0x00F5_F9FA;
    const LIGHT_TEXT_BGR: Dword = 0x0018_191A;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(cb: EnumProc, lparam: Lparam) -> Bool;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut Dword) -> Dword;
        fn IsWindowVisible(hwnd: Hwnd) -> Bool;
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: Hwnd,
            attr: Dword,
            pv_attr: *const c_void,
            cb_attr: Dword,
        ) -> Hresult;
    }

    struct ThemeCtx {
        pid: Dword,
        dark: bool,
    }

    unsafe extern "system" fn on_window(hwnd: Hwnd, lparam: Lparam) -> Bool {
        let ctx = unsafe { &*(lparam as *const ThemeCtx) };
        let mut pid: Dword = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == ctx.pid && IsWindowVisible(hwnd) != 0 {
                let dark_flag: Bool = i32::from(ctx.dark);
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    (&dark_flag as *const Bool).cast(),
                    size_of::<Bool>() as Dword,
                );
                let caption = if ctx.dark {
                    DARK_CAPTION_BGR
                } else {
                    LIGHT_CAPTION_BGR
                };
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_CAPTION_COLOR,
                    (&caption as *const Dword).cast(),
                    size_of::<Dword>() as Dword,
                );
                let text = if ctx.dark {
                    DARK_TEXT_BGR
                } else {
                    LIGHT_TEXT_BGR
                };
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_TEXT_COLOR,
                    (&text as *const Dword).cast(),
                    size_of::<Dword>() as Dword,
                );
            }
        }
        1
    }

    let ctx = ThemeCtx {
        pid: std::process::id(),
        dark,
    };
    unsafe {
        EnumWindows(on_window, (&ctx as *const ThemeCtx) as Lparam);
    }
}

#[cfg(not(windows))]
fn apply_titlebar_theme(_dark: bool) {}

struct UiImageCache {
    images: HashMap<AvatarKey, Image>,
    requested: HashSet<AvatarKey>,
    profile_backdrop: Option<Image>,
}

impl UiImageCache {
    fn new() -> Self {
        Self {
            images: HashMap::new(),
            requested: HashSet::new(),
            profile_backdrop: None,
        }
    }

    fn insert_decoded(&mut self, key: AvatarKey, decoded: &DecodedAvatar) {
        let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            &decoded.rgba,
            decoded.width,
            decoded.height,
        );
        self.images.insert(key, Image::from_rgba8(buf));
    }

    fn set_profile_backdrop(&mut self, decoded: &DecodedBackdrop) {
        let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            &decoded.rgba,
            decoded.width,
            decoded.height,
        );
        self.profile_backdrop = Some(Image::from_rgba8(buf));
    }

    fn reset_requested(&mut self) {
        self.requested.clear();
    }

    fn request_missing(&mut self, ctrl: &AppController, lcu: &LcuHandle) {
        for key in ctrl.required_avatar_keys() {
            if !self.images.contains_key(&key) && self.requested.insert(key) {
                lcu.request_avatar(key);
            }
        }
    }

    fn lookup_summoner(&self, id: Option<u64>) -> (bool, Image) {
        if let Some(icon_id) = id
            && let Some(img) = self.images.get(&AvatarKey::Summoner(icon_id))
        {
            return (true, img.clone());
        }
        (false, Image::default())
    }

    fn lookup_champion(&self, id: u64) -> (bool, Image) {
        if id > 0
            && let Some(img) = self.images.get(&AvatarKey::Champion(id))
        {
            return (true, img.clone());
        }
        (false, Image::default())
    }
}

fn build_group_card_models(
    drawn: Vec<DrawnGroupView>,
    is_ten: bool,
    imgs: &UiImageCache,
) -> (Vec<GroupCardItem>, Vec<GroupCardItem>) {
    let mut blue_cards = Vec::new();
    let mut red_cards = Vec::new();
    for g in drawn {
        let member_count = g.members.len();
        let chips: Vec<GroupMemberItem> = g
            .members
            .into_iter()
            .map(|m| {
                let (has_avatar, avatar) = imgs.lookup_summoner(m.profile_icon_id);
                GroupMemberItem {
                    seat: m.seat as i32,
                    name: m.name.clone().into(),
                    initial: avatar_initial(&m.name).into(),
                    factor_text: format!("×{}", format_factor(m.factor_hundredths)).into(),
                    factor_boosted: m.factor_hundredths > 100,
                    is_host: m.is_host,
                    has_avatar,
                    avatar,
                }
            })
            .collect();
        let card = GroupCardItem {
            group_label: g.group_label.into(),
            side: i32::from(g.side),
            multiplier: i32::from(g.multiplier),
            member_count_text: format!("{member_count} 人").into(),
            members: ModelRc::new(VecModel::from(chips)),
        };
        if is_ten && g.side == 200 {
            red_cards.push(card);
        } else {
            blue_cards.push(card);
        }
    }
    (blue_cards, red_cards)
}

fn sync_ui(ui: &AppWindow, ctrl: &AppController, imgs: &UiImageCache, sync_damage_inputs: bool) {
    // 0. Synced LOL Profile Backdrop
    if let Some(bg_img) = &imgs.profile_backdrop {
        ui.set_has_profile_backdrop(true);
        ui.set_profile_backdrop(bg_img.clone());
        ui.global::<Theme>().set_has_backdrop(true);
    } else {
        ui.set_has_profile_backdrop(false);
        ui.set_profile_backdrop(Image::default());
        ui.global::<Theme>().set_has_backdrop(false);
    }
    ui.set_backdrop_status_text(ctrl.profile_backdrop_status_text().into());

    // 1. Minimalist single-line top bar status
    let conn_state = match ctrl.lcu.connection {
        LcuConnectionState::Connected(_) => 1,
        LcuConnectionState::ElevationRequired => 2,
        LcuConnectionState::Initializing => 3,
        LcuConnectionState::Waiting => 0,
    };
    ui.set_lcu_conn_state(conn_state);
    ui.set_topbar_status_text(ctrl.topbar_status_text().into());

    // 2. Toast
    ui.set_toast_text(ctrl.toast.clone().into());
    ui.set_toast_is_error(ctrl.toast_is_error);

    // 3. Stage & Room Config
    ui.set_stage_title(ctrl.stage_title().into());
    ui.set_mode_index(ctrl.mode_preset.as_index());
    ui.set_workflow_step(ctrl.workflow_step());
    ui.set_timing_index(ctrl.draw_timing.as_index());
    ui.set_is_rules_locked(ctrl.is_rules_locked());
    ui.set_is_in_game_locked(ctrl.in_game_locked);
    let validation_hint = if ctrl.members.is_empty() {
        String::new()
    } else {
        ctrl.room_valid_for_mode()
            .err()
            .map(str::to_owned)
            .unwrap_or_default()
    };
    ui.set_room_validation_hint(validation_hint.into());

    // 4. Members list
    let member_items: Vec<MemberItem> = ctrl
        .members
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let f = ctrl.member_factor_hundredths(i);
            let (has_avatar, avatar) = imgs.lookup_summoner(m.profile_icon_id);
            MemberItem {
                seat: i as i32,
                name: m.name.clone().into(),
                initial: avatar_initial(&m.name).into(),
                side: i32::from(m.side),
                is_host: i == ctrl.host_index,
                factor_text: format!("×{}", format_factor(f)).into(),
                factor_boosted: f > 100,
                has_avatar,
                avatar,
            }
        })
        .collect();
    ui.set_members(ModelRc::new(VecModel::from(member_items)));

    // 5. Drawn groups (skip overwriting while shuffle animation is actively cycling preview frames)
    let is_ten = ctrl.mode_preset == RoomModePreset::Custom10 || ctrl.members.len() == 10;
    ui.set_is_ten_mode(is_ten);
    if !ui.get_is_shuffling() {
        let drawn = ctrl.drawn_groups_view();
        ui.set_has_drawn_groups(!drawn.is_empty());
        let (blue_cards, red_cards) = build_group_card_models(drawn, is_ten, imgs);
        ui.set_blue_groups(ModelRc::new(VecModel::from(blue_cards)));
        ui.set_red_groups(ModelRc::new(VecModel::from(red_cards)));
    }

    // 6. Claude Bottom Card Factor & Vote Panel state
    ui.set_vote_notice_text(ctrl.last_vote_notice.clone().into());
    ui.set_vote_notice_success(ctrl.last_vote_notice_is_success);
    if let Some(target) = ctrl.vote_draft_target.filter(|&i| i < ctrl.members.len()) {
        let m = &ctrl.members[target];
        let (has_avatar, avatar) = imgs.lookup_summoner(m.profile_icon_id);
        ui.set_vote_target_seat(target as i32);
        ui.set_vote_target_name(m.name.clone().into());
        ui.set_vote_target_initial(avatar_initial(&m.name).into());
        ui.set_vote_target_has_avatar(has_avatar);
        ui.set_vote_target_avatar(avatar);
        ui.set_vote_target_current_factor(
            format!("×{}", format_factor(ctrl.member_factor_hundredths(target))).into(),
        );
    } else {
        ui.set_vote_target_seat(-1);
        ui.set_vote_target_name("未选择".into());
        ui.set_vote_target_initial("?".into());
        ui.set_vote_target_has_avatar(false);
        ui.set_vote_target_avatar(Image::default());
        ui.set_vote_target_current_factor("×1.00".into());
    }
    ui.set_vote_draft_factor(ctrl.vote_draft_factor_text.clone().into());
    ui.set_vote_draft_hundredths(ctrl.draft_factor_hundredths());
    ui.set_vote_solo_combined_text(ctrl.draft_solo_combined_text().into());
    ui.set_vote_threshold_preview(ctrl.draft_threshold_preview().into());

    if let Some(pv) = ctrl.pending_vote_view() {
        ui.set_has_pending_vote(true);
        let factor_str = format_factor(pv.factor_hundredths);
        ui.set_pending_vote_title(format!("为「{}」申请 ×{}", pv.target_name, factor_str).into());
        ui.set_pending_vote_progress_text(
            format!(
                "赞成 {} / {} 票 · 反对 {} 票",
                pv.yes_count, pv.needed, pv.no_count
            )
            .into(),
        );
        ui.set_pending_vote_summary(
            format!(
                "系数投票进行中：为「{}」申请 ×{} · 当前 {} / {} 票",
                pv.target_name, factor_str, pv.yes_count, pv.needed
            )
            .into(),
        );
        let ratio = if pv.needed == 0 {
            1.0
        } else {
            (pv.yes_count as f32 / pv.needed as f32).clamp(0.0, 1.0)
        };
        ui.set_pending_vote_ratio(ratio);
        let voters: Vec<VoterItem> = pv
            .voters
            .into_iter()
            .map(|v| {
                let (has_avatar, avatar) = imgs.lookup_summoner(v.profile_icon_id);
                VoterItem {
                    seat: v.seat as i32,
                    name: v.name.clone().into(),
                    initial: avatar_initial(&v.name).into(),
                    is_host: v.is_host,
                    is_excluded: v.is_excluded,
                    ballot_state: match v.ballot {
                        None => 0,
                        Some(true) => 1,
                        Some(false) => 2,
                    },
                    has_avatar,
                    avatar,
                }
            })
            .collect();
        ui.set_pending_voters(ModelRc::new(VecModel::from(voters)));
    } else {
        ui.set_has_pending_vote(false);
        ui.set_pending_vote_title(SharedString::default());
        ui.set_pending_vote_progress_text(SharedString::default());
        ui.set_pending_vote_summary(SharedString::default());
        ui.set_pending_vote_ratio(0.0);
        ui.set_pending_voters(ModelRc::new(VecModel::from(Vec::<VoterItem>::new())));
    }

    // 7. Damage Inputs (Manual Modal)
    if sync_damage_inputs {
        let dmg_items: Vec<DamageInputItem> = ctrl
            .members
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let (has_avatar, avatar) = imgs.lookup_summoner(m.profile_icon_id);
                DamageInputItem {
                    seat: i as i32,
                    name: m.name.clone().into(),
                    initial: avatar_initial(&m.name).into(),
                    side: i32::from(m.side),
                    champion_label: ctrl
                        .champion_labels
                        .get(i)
                        .cloned()
                        .unwrap_or_else(|| "手动录入".into())
                        .into(),
                    factor_text: format!("×{}", format_factor(ctrl.member_factor_hundredths(i)))
                        .into(),
                    damage_text: ctrl
                        .damage_inputs
                        .get(i)
                        .cloned()
                        .unwrap_or_default()
                        .into(),
                    has_avatar,
                    avatar,
                }
            })
            .collect();
        ui.set_damage_inputs(ModelRc::new(VecModel::from(dmg_items)));
    }

    // 8. Settlement View (Hero Champion Banner + Dual-Layer Damage Comparison Bars)
    if let Some(rec) = &ctrl.last_settlement {
        ui.set_has_last_settlement(true);
        ui.set_last_settlement_is_remake(rec.is_remake);
        let clean_mode = rec
            .mode_label
            .split('｜')
            .next()
            .unwrap_or(&rec.mode_label)
            .split('（')
            .next()
            .unwrap_or(&rec.mode_label);
        let source_tag = if rec.from_lcu {
            "LCU 自动采集"
        } else {
            "手动结算"
        };
        ui.set_last_settlement_header(
            format!("第 {} 局 · {} · {}", rec.round_seq, clean_mode, source_tag).into(),
        );

        let has_red = rec.groups.iter().any(|g| g.side == 200);
        let mut max_scale_blue: u64 = 1;
        let mut max_scale_red: u64 = 1;
        for g in &rec.groups {
            let raw_sum: u64 = g.members.iter().map(|m| u64::from(m.raw_damage)).sum();
            let group_peak = g.points100.max(raw_sum.saturating_mul(100));
            if has_red && g.side == 200 {
                max_scale_red = max_scale_red.max(group_peak);
            } else {
                max_scale_blue = max_scale_blue.max(group_peak);
            }
        }

        let mut s_blue = Vec::new();
        let mut s_red = Vec::new();
        let mut hero_group: Option<(String, String, String, Vec<SettlementMemberItem>)> = None;

        for g in &rec.groups {
            let members: Vec<SettlementMemberItem> = g
                .members
                .iter()
                .map(|m| {
                    let (has_avatar, avatar) = imgs.lookup_summoner(m.profile_icon_id);
                    let (has_champ, champ_icon) = imgs.lookup_champion(m.champion_id);
                    let mult_text = match (m.factor_hundredths > 100, m.group_multiplier > 1) {
                        (true, true) => {
                            format!(
                                "×{} · 单人×{}",
                                format_factor(m.factor_hundredths),
                                m.group_multiplier
                            )
                        }
                        (true, false) => format!("×{}", format_factor(m.factor_hundredths)),
                        (false, true) => format!("单人×{}", m.group_multiplier),
                        (false, false) => "×1.00".into(),
                    };
                    SettlementMemberItem {
                        name: m.name.clone().into(),
                        initial: avatar_initial(&m.name).into(),
                        champion_label: m.champion_label.clone().into(),
                        raw_damage_text: format_int_commas(u64::from(m.raw_damage)).into(),
                        multiplier_text: mult_text.into(),
                        points_text: format_points100(m.points100).into(),
                        factor_boosted: m.factor_hundredths > 100 || m.group_multiplier > 1,
                        has_avatar,
                        avatar,
                        has_champ,
                        champ_icon,
                    }
                })
                .collect();

            if g.winner && hero_group.is_none() {
                let names: Vec<&str> = g.members.iter().map(|m| m.name.as_str()).collect();
                let sub = if rec.groups.len() == 1 && g.members.len() == 1 {
                    "单人体验 · 独立计分".to_owned()
                } else {
                    let mult_hint = if g.multiplier > 1 {
                        " · 单人双倍"
                    } else {
                        ""
                    };
                    format!("{}{}", names.join("  +  "), mult_hint)
                };
                hero_group = Some((
                    g.group_label.clone(),
                    format_points100(g.points100),
                    sub,
                    members.clone(),
                ));
            }

            let raw_sum: u64 = g.members.iter().map(|m| u64::from(m.raw_damage)).sum();
            let raw_points100 = raw_sum.saturating_mul(100);
            let scale = if has_red && g.side == 200 {
                max_scale_red
            } else {
                max_scale_blue
            };
            let raw_ratio = (raw_points100 as f32 / scale as f32).clamp(0.0, 1.0);
            let final_ratio = (g.points100 as f32 / scale as f32).clamp(0.0, 1.0);
            let is_boosted_group =
                g.multiplier > 1 || g.members.iter().any(|m| m.factor_hundredths > 100);

            let card = SettlementGroupItem {
                group_label: g.group_label.clone().into(),
                rank_label: rank_label(g.rank_in_side).into(),
                side: i32::from(g.side),
                multiplier: i32::from(g.multiplier),
                points_text: format_points100(g.points100).into(),
                raw_total_text: format_int_commas(raw_sum).into(),
                raw_ratio,
                final_ratio,
                is_boosted_group,
                winner: g.winner,
                members: ModelRc::new(VecModel::from(members)),
            };
            if has_red && g.side == 200 {
                s_red.push(card);
            } else {
                s_blue.push(card);
            }
        }

        if let Some((label, score, sub, members)) = hero_group {
            ui.set_hero_group_label(label.into());
            ui.set_hero_score_text(score.into());
            ui.set_hero_subtitle(sub.into());
            ui.set_hero_members(ModelRc::new(VecModel::from(members)));
        } else {
            ui.set_hero_group_label(SharedString::default());
            ui.set_hero_score_text(SharedString::default());
            ui.set_hero_subtitle(SharedString::default());
            ui.set_hero_members(ModelRc::new(VecModel::from(
                Vec::<SettlementMemberItem>::new(),
            )));
        }

        ui.set_settled_blue_groups(ModelRc::new(VecModel::from(s_blue)));
        ui.set_settled_red_groups(ModelRc::new(VecModel::from(s_red)));
    } else {
        ui.set_has_last_settlement(false);
        ui.set_last_settlement_is_remake(false);
        ui.set_last_settlement_header(SharedString::default());
        ui.set_hero_group_label(SharedString::default());
        ui.set_hero_score_text(SharedString::default());
        ui.set_hero_subtitle(SharedString::default());
        ui.set_hero_members(ModelRc::new(VecModel::from(
            Vec::<SettlementMemberItem>::new(),
        )));
        ui.set_settled_blue_groups(ModelRc::new(VecModel::from(
            Vec::<SettlementGroupItem>::new(),
        )));
        ui.set_settled_red_groups(ModelRc::new(VecModel::from(
            Vec::<SettlementGroupItem>::new(),
        )));
    }

    // 9. Session Cumulative Leaderboard (View 2)
    ui.set_valid_game_count(ctrl.valid_game_count() as i32);
    ui.set_remake_count(ctrl.remake_count() as i32);
    let (leader_name, leader_sub) = ctrl.top_win_leader();
    ui.set_top_leader_name(leader_name.into());
    ui.set_top_leader_sub(leader_sub.into());
    let (top_dmg, top_dmg_sub) = ctrl.top_single_game_damage();
    ui.set_top_damage_value(top_dmg.into());
    ui.set_top_damage_sub(top_dmg_sub.into());

    let stats: Vec<SessionStatItem> = ctrl
        .session_leaderboard()
        .into_iter()
        .enumerate()
        .map(|(idx, s)| {
            let (has_avatar, avatar) = imgs.lookup_summoner(s.profile_icon_id);
            let wins_rate = if s.games == 0 {
                "—".into()
            } else {
                format!("{} 胜 · {:.0}%", s.wins, s.win_rate_pct)
            };
            SessionStatItem {
                rank: (idx + 1) as i32,
                name: s.name.clone().into(),
                initial: avatar_initial(&s.name).into(),
                side: i32::from(s.side),
                is_host: s.is_host,
                factor_text: format!("×{}", format_factor(s.factor_hundredths)).into(),
                factor_boosted: s.factor_hundredths > 100,
                games_text: s.games.to_string().into(),
                wins_rate_text: wins_rate.into(),
                avg_raw_text: format_int_commas(s.avg_raw.round() as u64).into(),
                max_raw_text: format_int_commas(u64::from(s.max_raw)).into(),
                has_avatar,
                avatar,
            }
        })
        .collect();
    ui.set_session_stats(ModelRc::new(VecModel::from(stats)));

    let history_rows: Vec<HistoryRowItem> = ctrl
        .history
        .iter()
        .map(|h| HistoryRowItem {
            round_label: format!("第 {} 局", h.round_seq).into(),
            mode_label: h.mode_label.clone().into(),
            is_remake: h.is_remake,
            from_lcu: h.from_lcu,
            summary_text: h.winner_summary.clone().into(),
        })
        .collect();
    ui.set_match_history(ModelRc::new(VecModel::from(history_rows)));
}

struct LaunchOptions {
    dir: Option<PathBuf>,
    demo5: bool,
    demo10: bool,
    demo_solo: bool,
    initial_tab: i32,
    light_theme: bool,
    backdrop_mode: i32,
}

fn parse_launch_options() -> LaunchOptions {
    let mut opts = LaunchOptions {
        dir: None,
        demo5: false,
        demo10: false,
        demo_solo: false,
        initial_tab: 0,
        light_theme: false,
        backdrop_mode: 0,
    };
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--dir") => {
                if let Some(p) = args.next() {
                    opts.dir = Some(PathBuf::from(p));
                }
            }
            Some("--demo" | "--demo5") => opts.demo5 = true,
            Some("--demo-10") => opts.demo10 = true,
            Some("--demo-solo") => opts.demo_solo = true,
            Some("--light") => opts.light_theme = true,
            Some("--backdrop-mode") => {
                if let Some(v) = args
                    .next()
                    .and_then(|s| s.to_str().and_then(|t| t.parse::<i32>().ok()))
                {
                    opts.backdrop_mode = v.clamp(0, 2);
                }
            }
            Some("--tab") => {
                if let Some(v) = args
                    .next()
                    .and_then(|s| s.to_str().and_then(|t| t.parse::<i32>().ok()))
                {
                    opts.initial_tab = v.clamp(0, 2);
                }
            }
            _ => {}
        }
    }
    opts
}

fn main() -> Result<(), slint::PlatformError> {
    let opts = parse_launch_options();
    let ui = AppWindow::new()?;

    // Apply Claude theme initial settings
    let initial_dark = !opts.light_theme;
    ui.global::<Theme>().set_dark_theme(initial_dark);
    ui.global::<Theme>().set_backdrop_mode(opts.backdrop_mode);

    // Apply Icon 09 (Minimalist ARAM Sharp A) runtime window icon
    let (icon_w, icon_h, icon_rgba) = generate_app_icon_rgba();
    let icon_buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&icon_rgba, icon_w, icon_h);
    ui.set_app_icon(Image::from_rgba8(icon_buf));
    ui.set_active_tab(opts.initial_tab);

    let state = Rc::new(RefCell::new(AppController::new()));
    let img_cache = Rc::new(RefCell::new(UiImageCache::new()));
    let shuffle_timer = Rc::new(slint::Timer::default());

    if opts.demo5 {
        state.borrow_mut().load_demo_5_showcase();
    } else if opts.demo10 {
        let mut s = state.borrow_mut();
        s.load_demo_10();
        s.draw_groups();
    } else if opts.demo_solo {
        state.borrow_mut().load_demo_solo();
    }
    sync_ui(&ui, &state.borrow(), &img_cache.borrow(), true);

    type UiBridgeEntry = (
        slint::Weak<AppWindow>,
        Rc<RefCell<AppController>>,
        Rc<RefCell<UiImageCache>>,
        Rc<RefCell<Option<Rc<LcuHandle>>>>,
    );
    thread_local! {
        static UI_BRIDGE: RefCell<Option<UiBridgeEntry>> = const { RefCell::new(None) };
    }
    let lcu_slot: Rc<RefCell<Option<Rc<LcuHandle>>>> = Rc::new(RefCell::new(None));
    UI_BRIDGE.with(|cell| {
        *cell.borrow_mut() = Some((
            ui.as_weak(),
            Rc::clone(&state),
            Rc::clone(&img_cache),
            Rc::clone(&lcu_slot),
        ));
    });

    let lcu_handle = Rc::new(spawn_background_poller(opts.dir, move |event| {
        let _ = slint::invoke_from_event_loop(move || {
            UI_BRIDGE.with(|cell| {
                if let Some((weak, ctrl_rc, imgs_rc, lcu_ref)) = cell.borrow().as_ref()
                    && let Some(window) = weak.upgrade()
                {
                    let mut ctrl = ctrl_rc.borrow_mut();
                    let mut imgs = imgs_rc.borrow_mut();

                    match event {
                        LcuEvent::AvatarLoaded { key, avatar } => {
                            imgs.insert_decoded(key, &avatar);
                            ctrl.handle_lcu_event(LcuEvent::AvatarLoaded { key, avatar });
                            sync_ui(&window, &ctrl, &imgs, false);
                        }
                        LcuEvent::ProfileBackdropLoaded { skin_id, backdrop } => {
                            imgs.set_profile_backdrop(&backdrop);
                            ctrl.handle_lcu_event(LcuEvent::ProfileBackdropLoaded {
                                skin_id,
                                backdrop,
                            });
                            sync_ui(&window, &ctrl, &imgs, false);
                        }
                        other => {
                            let is_outcome = matches!(other, LcuEvent::MatchOutcome { .. });
                            let was_connected =
                                matches!(ctrl.lcu.connection, LcuConnectionState::Connected(_));
                            let prev_members_len = ctrl.members.len();
                            ctrl.handle_lcu_event(other);
                            let now_connected =
                                matches!(ctrl.lcu.connection, LcuConnectionState::Connected(_));
                            if !was_connected && now_connected {
                                imgs.reset_requested();
                            }
                            if now_connected && let Some(handle) = lcu_ref.borrow().as_ref() {
                                imgs.request_missing(&ctrl, handle);
                            }
                            let members_changed = ctrl.members.len() != prev_members_len;
                            sync_ui(&window, &ctrl, &imgs, is_outcome || members_changed);
                            if is_outcome && ctrl.last_settlement.is_some() {
                                window.set_active_tab(1);
                            }
                        }
                    }
                }
            });
        });
    }));
    *lcu_slot.borrow_mut() = Some(Rc::clone(&lcu_handle));

    // Request any demo/initial avatar keys right away so local LCU delivers them as soon as connected
    img_cache
        .borrow_mut()
        .request_missing(&state.borrow(), &lcu_handle);

    // Wire UI callbacks
    ui.on_theme_changed(move |dark| {
        apply_titlebar_theme(dark);
    });
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        let lcu = Rc::clone(&lcu_handle);
        ui.on_sync_lcu_lobby(move || {
            lcu.request_refresh();
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.sync_from_lcu_lobby();
                let mut cache = imgs.borrow_mut();
                cache.request_missing(&ctrl, &lcu);
                sync_ui(&w, &ctrl, &cache, true);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        let lcu = Rc::clone(&lcu_handle);
        ui.on_load_demo_5(move || {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.load_demo_5_showcase();
                let mut cache = imgs.borrow_mut();
                cache.request_missing(&ctrl, &lcu);
                sync_ui(&w, &ctrl, &cache, true);
                w.set_active_tab(0);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        let lcu = Rc::clone(&lcu_handle);
        ui.on_load_demo_10(move || {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.load_demo_10();
                ctrl.draw_groups();
                let mut cache = imgs.borrow_mut();
                cache.request_missing(&ctrl, &lcu);
                sync_ui(&w, &ctrl, &cache, true);
                w.set_active_tab(0);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_dismiss_toast(move || {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.toast.clear();
                sync_ui(&w, &ctrl, &imgs.borrow(), false);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_select_mode(move |idx| {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.set_mode_preset(RoomModePreset::from_index(idx));
                sync_ui(&w, &ctrl, &imgs.borrow(), true);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_select_timing(move |idx| {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.set_draw_timing(DrawTiming::from_index(idx));
                sync_ui(&w, &ctrl, &imgs.borrow(), false);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_toggle_lock(move || {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.toggle_manual_lock();
                sync_ui(&w, &ctrl, &imgs.borrow(), false);
            }
        });
    }
    {
        // Random grouping with 450ms (5 steps x 90ms) Slint Timer shuffle animation;
        // timer stops immediately upon settling so idle CPU remains strictly 0%.
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        let timer = Rc::clone(&shuffle_timer);
        ui.on_draw_groups(move || {
            let Some(w) = ui_weak.upgrade() else {
                return;
            };
            let should_animate = {
                let ctrl = state.borrow();
                ctrl.members.len() >= 2 && ctrl.can_draw_groups()
            };
            if !should_animate {
                let mut ctrl = state.borrow_mut();
                ctrl.draw_groups();
                sync_ui(&w, &ctrl, &imgs.borrow(), true);
                return;
            }

            {
                let mut ctrl = state.borrow_mut();
                if !ctrl.draw_groups() {
                    sync_ui(&w, &ctrl, &imgs.borrow(), true);
                    return;
                }
            }

            w.set_has_drawn_groups(true);
            w.set_is_shuffling(true);
            w.set_shuffle_tick(0);

            // Show immediate first shuffle frame
            {
                let ctrl = state.borrow();
                let is_ten =
                    ctrl.mode_preset == RoomModePreset::Custom10 || ctrl.members.len() == 10;
                let preview = ctrl.shuffled_preview_groups();
                let (blue, red) = build_group_card_models(preview, is_ten, &imgs.borrow());
                w.set_blue_groups(ModelRc::new(VecModel::from(blue)));
                w.set_red_groups(ModelRc::new(VecModel::from(red)));
            }

            let step_counter = Rc::new(RefCell::new(0i32));
            let ui_weak_t = ui_weak.clone();
            let state_t = Rc::clone(&state);
            let imgs_t = Rc::clone(&imgs);
            let timer_stop = Rc::clone(&timer);

            timer.start(
                slint::TimerMode::Repeated,
                Duration::from_millis(90),
                move || {
                    let mut step = step_counter.borrow_mut();
                    *step += 1;
                    let current_step = *step;
                    drop(step);

                    let Some(win) = ui_weak_t.upgrade() else {
                        timer_stop.stop();
                        return;
                    };

                    if current_step < 5 {
                        win.set_shuffle_tick(current_step);
                        let ctrl = state_t.borrow();
                        let is_ten = ctrl.mode_preset == RoomModePreset::Custom10
                            || ctrl.members.len() == 10;
                        let preview = ctrl.shuffled_preview_groups();
                        let (blue, red) =
                            build_group_card_models(preview, is_ten, &imgs_t.borrow());
                        win.set_blue_groups(ModelRc::new(VecModel::from(blue)));
                        win.set_red_groups(ModelRc::new(VecModel::from(red)));
                    } else {
                        timer_stop.stop();
                        win.set_is_shuffling(false);
                        win.set_shuffle_tick(0);
                        let ctrl = state_t.borrow();
                        sync_ui(&win, &ctrl, &imgs_t.borrow(), true);
                    }
                },
            );
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_add_member(move |name, side| {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.add_member(name.as_str(), side as u16);
                sync_ui(&w, &ctrl, &imgs.borrow(), true);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_remove_member(move |seat| {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                if seat >= 0 {
                    ctrl.remove_member(seat as usize);
                }
                sync_ui(&w, &ctrl, &imgs.borrow(), true);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_set_host(move |seat| {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                if seat >= 0 {
                    ctrl.set_host(seat as usize);
                }
                sync_ui(&w, &ctrl, &imgs.borrow(), false);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_toggle_member_side(move |seat| {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                if seat >= 0 {
                    ctrl.toggle_member_side(seat as usize);
                }
                sync_ui(&w, &ctrl, &imgs.borrow(), true);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_select_vote_target(move |seat| {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                if seat >= 0 {
                    ctrl.select_vote_target(seat as usize);
                }
                sync_ui(&w, &ctrl, &imgs.borrow(), false);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_step_draft_factor(move |delta| {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.step_draft_factor(delta);
                sync_ui(&w, &ctrl, &imgs.borrow(), false);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_set_draft_factor_hundredths(move |h| {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.set_draft_factor_hundredths(h);
                sync_ui(&w, &ctrl, &imgs.borrow(), false);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_set_draft_factor_text(move |text| {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.set_draft_factor_text(text.as_str());
                sync_ui(&w, &ctrl, &imgs.borrow(), false);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_start_factor_vote(move || {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                let ok = ctrl.start_factor_vote();
                let resolved = ok && ctrl.pending_vote_view().is_none();
                sync_ui(&w, &ctrl, &imgs.borrow(), true);
                if resolved && ctrl.last_vote_notice_is_success {
                    w.set_show_vote_panel(false);
                }
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_cast_vote(move |seat, yes| {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                if seat >= 0 {
                    ctrl.cast_vote(seat as usize, yes);
                }
                let finished = ctrl.pending_vote_view().is_none();
                sync_ui(&w, &ctrl, &imgs.borrow(), true);
                if finished && ctrl.last_vote_notice_is_success {
                    w.set_show_vote_panel(false);
                }
            }
        });
    }
    {
        let state = Rc::clone(&state);
        ui.on_update_damage_input(move |seat, text| {
            if seat >= 0 {
                state
                    .borrow_mut()
                    .set_damage_input(seat as usize, text.as_str());
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        let lcu = Rc::clone(&lcu_handle);
        ui.on_fill_mock_damages(move || {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.fill_mock_damages();
                let mut cache = imgs.borrow_mut();
                cache.request_missing(&ctrl, &lcu);
                sync_ui(&w, &ctrl, &cache, true);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        let lcu = Rc::clone(&lcu_handle);
        ui.on_settle_manual(move || {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.settle_manual();
                let mut cache = imgs.borrow_mut();
                cache.request_missing(&ctrl, &lcu);
                sync_ui(&w, &ctrl, &cache, true);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_mark_remake(move || {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.mark_remake(false);
                sync_ui(&w, &ctrl, &imgs.borrow(), true);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_copy_match_summary(move || {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                if let Some(text) = ctrl.format_match_summary() {
                    match clipboard::write_text(&text) {
                        Ok(()) => ctrl.set_toast("已复制本局战绩摘要到剪贴板", false),
                        Err(e) => ctrl.set_toast(e, true),
                    }
                } else {
                    ctrl.set_toast("当前暂无可复制的结算战绩", true);
                }
                sync_ui(&w, &ctrl, &imgs.borrow(), false);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_copy_session_summary(move || {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                if let Some(text) = ctrl.format_session_summary() {
                    match clipboard::write_text(&text) {
                        Ok(()) => ctrl.set_toast("已复制当晚总榜到剪贴板", false),
                        Err(e) => ctrl.set_toast(e, true),
                    }
                } else {
                    ctrl.set_toast("当前暂无可复制的总榜数据", true);
                }
                sync_ui(&w, &ctrl, &imgs.borrow(), false);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = Rc::clone(&state);
        let imgs = Rc::clone(&img_cache);
        ui.on_reset_session(move || {
            if let Some(w) = ui_weak.upgrade() {
                let mut ctrl = state.borrow_mut();
                ctrl.reset_session();
                sync_ui(&w, &ctrl, &imgs.borrow(), true);
            }
        });
    }

    let _titlebar_timer = slint::Timer::default();
    _titlebar_timer.start(
        slint::TimerMode::SingleShot,
        Duration::from_millis(60),
        move || apply_titlebar_theme(initial_dark),
    );

    let result = ui.run();
    shuffle_timer.stop();
    lcu_handle.stop();
    UI_BRIDGE.with(|cell| {
        *cell.borrow_mut() = None;
    });
    result
}
