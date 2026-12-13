//! 房间内用固定席位标识玩家。更换名单时应重新绑定席位并废弃旧投票。
use rand::seq::SliceRandom;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Factor(u16);
impl Factor {
    pub fn parse(input: &str) -> Option<Self> {
        let (int, frac) = input.split_once('.').unwrap_or((input, "00"));
        if !int.bytes().all(|b| b.is_ascii_digit())
            || !matches!(frac.len(), 1 | 2)
            || !frac.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let int = int.parse::<u16>().ok()?;
        if !(1..=5).contains(&int) {
            return None;
        }
        let units = int * 100 + frac.parse::<u16>().ok()? * if frac.len() == 1 { 10 } else { 1 };
        (units <= 500).then_some(Self(units))
    }
    pub fn hundredths(self) -> u16 {
        self.0
    }
    pub fn from_hundredths(units: u16) -> Option<Self> {
        (100..=500).contains(&units).then_some(Self(units))
    }
    pub fn format(self) -> String {
        format!("{}.{:02}", self.0 / 100, self.0 % 100)
    }
}

pub struct Vote {
    pub target: usize,
    pub factor: Factor,
    pub needed: usize,
    ballots: Vec<Option<bool>>,
    excluded: Option<usize>,
}
impl Vote {
    pub fn start(n: usize, host: usize, target: usize, factor: Factor) -> Option<Self> {
        if !(1..=5).contains(&n) && n != 10 || host >= n || target >= n {
            return None;
        }
        let excluded = (target != host).then_some(target);
        let voters = n - usize::from(excluded.is_some());
        let mut ballots = vec![None; n];
        ballots[host] = Some(true);
        Some(Self {
            target,
            factor,
            needed: voters * 2 / 3 + 1,
            ballots,
            excluded,
        })
    }
    pub fn approved(&self) -> bool {
        self.ballots.iter().filter(|v| **v == Some(true)).count() >= self.needed
    }
    pub fn cast(&mut self, player: usize, yes: bool) -> bool {
        if self.approved()
            || Some(player) == self.excluded
            || player >= self.ballots.len()
            || self.ballots[player].is_some()
        {
            return false;
        }
        self.ballots[player] = Some(yes);
        true
    }
    pub fn ballots(&self) -> &[Option<bool>] {
        &self.ballots
    }
    pub fn excluded(&self) -> Option<usize> {
        self.excluded
    }
    pub fn yes_count(&self) -> usize {
        self.ballots.iter().filter(|v| **v == Some(true)).count()
    }
    pub fn no_count(&self) -> usize {
        self.ballots.iter().filter(|v| **v == Some(false)).count()
    }
    pub fn eligible_count(&self) -> usize {
        self.ballots.len() - usize::from(self.excluded.is_some())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub side: u16,
    pub members: Vec<usize>,
    pub multiplier: u8,
}
#[derive(Clone, Copy)]
pub enum Mode {
    Solo,
    Pairs,
}
pub fn draw(sides: &[u16], mode: Mode) -> Option<Vec<Group>> {
    let mut teams = std::collections::BTreeMap::<u16, Vec<usize>>::new();
    for (i, &side) in sides.iter().enumerate() {
        teams.entry(side).or_default().push(i);
    }
    match sides.len() {
        1 if teams.len() == 1 && matches!(mode, Mode::Solo) => {}
        2..=5 if teams.len() == 1 => {}
        10 if teams.len() == 2 && teams.values().all(|t| t.len() == 5) => {}
        _ => return None,
    }
    let mut groups = Vec::new();
    for (side, mut players) in teams {
        let size = match mode {
            Mode::Pairs if players.len() > 2 => {
                players.shuffle(&mut rand::rng());
                2
            }
            _ => 1,
        };
        for chunk in players.chunks(size) {
            groups.push(Group {
                side,
                members: chunk.to_vec(),
                multiplier: if size == 2 && chunk.len() == 1 { 2 } else { 1 },
            });
        }
    }
    Some(groups)
}

#[derive(Default, Debug, Clone)]
pub struct Stats {
    pub games: u64,
    pub wins: u64,
    pub raw: u64,
    pub points100: u64,
}
pub struct Room {
    host: usize,
    sides: Vec<u16>,
    factors: Vec<Factor>,
    pending: Option<Vote>,
    locked: Option<(u64, Vec<Group>)>,
    finished: HashSet<u64>,
    stats: Vec<Stats>,
}
pub struct ResultRow {
    pub group: Group,
    pub points100: u64,
    pub winner: bool,
}
impl Room {
    pub fn new(sides: Vec<u16>, host: usize) -> Option<Self> {
        let n = sides.len();
        draw(&sides, Mode::Solo)?;
        (host < n).then(|| Self {
            host,
            sides,
            factors: vec![Factor(100); n],
            pending: None,
            locked: None,
            finished: HashSet::new(),
            stats: vec![Stats::default(); n],
        })
    }
    pub fn stats(&self) -> &[Stats] {
        &self.stats
    }
    pub fn factors(&self) -> &[Factor] {
        &self.factors
    }
    pub fn host(&self) -> usize {
        self.host
    }
    pub fn sides(&self) -> &[u16] {
        &self.sides
    }
    pub fn pending_vote(&self) -> Option<&Vote> {
        self.pending.as_ref()
    }
    pub fn locked(&self) -> Option<(u64, &[Group])> {
        self.locked.as_ref().map(|(id, g)| (*id, g.as_slice()))
    }
    pub fn set_host(&mut self, host: usize) -> bool {
        if self.locked.is_some() || host >= self.sides.len() {
            return false;
        }
        if self.host != host {
            self.host = host;
            self.pending = None;
        }
        true
    }
    pub fn cancel_lock(&mut self) -> bool {
        self.locked.take().is_some()
    }
    pub fn bind_locked_game_id(&mut self, game: u64) -> bool {
        if game == 0 || self.finished.contains(&game) {
            return false;
        }
        if let Some((id, _)) = &mut self.locked {
            *id = game;
            true
        } else {
            false
        }
    }
    pub fn is_finished(&self, game: u64) -> bool {
        self.finished.contains(&game)
    }
    pub fn restore_factors_and_stats(
        &mut self,
        restored_factors: &[Option<Factor>],
        restored_stats: &[Option<Stats>],
    ) {
        if self.locked.is_some() || self.pending.is_some() {
            return;
        }
        for (i, slot) in restored_factors.iter().enumerate() {
            if let Some(f) = slot
                && let Some(dst) = self.factors.get_mut(i)
            {
                *dst = *f;
            }
        }
        for (i, slot) in restored_stats.iter().enumerate() {
            if let Some(s) = slot
                && let Some(dst) = self.stats.get_mut(i)
            {
                *dst = s.clone();
            }
        }
    }
    pub fn propose(&mut self, by: usize, target: usize, factor: Factor) -> bool {
        if by != self.host || self.locked.is_some() || self.pending.is_some() {
            return false;
        }
        let Some(v) = Vote::start(self.sides.len(), self.host, target, factor) else {
            return false;
        };
        self.pending = Some(v);
        self.apply_vote();
        true
    }
    fn apply_vote(&mut self) {
        if let Some(v) = &self.pending {
            if v.approved() {
                self.factors[v.target] = v.factor;
                self.pending = None;
            } else if v
                .ballots
                .iter()
                .enumerate()
                .filter(|(i, b)| Some(*i) != v.excluded && **b != Some(false))
                .count()
                < v.needed
            {
                self.pending = None;
            }
        }
    }
    pub fn vote(&mut self, by: usize, yes: bool) -> bool {
        if !self.pending.as_mut().is_some_and(|v| v.cast(by, yes)) {
            return false;
        }
        self.apply_vote();
        true
    }
    pub fn lock(&mut self, game: u64, mode: Mode) -> Option<&[Group]> {
        if game == 0 || self.locked.is_some() || self.finished.contains(&game) {
            return None;
        }
        let groups = draw(&self.sides, mode)?;
        self.pending = None;
        self.locked = Some((game, groups));
        Some(&self.locked.as_ref()?.1)
    }
    pub fn remake(&mut self, game: u64) -> bool {
        if self.locked.as_ref().is_none_or(|(id, _)| *id != game) {
            return false;
        }
        self.finished.insert(game);
        self.locked = None;
        true
    }
    pub fn settle(&mut self, game: u64, raw: &[u32]) -> Option<Vec<ResultRow>> {
        let (id, groups) = self.locked.as_ref()?;
        if *id != game || raw.len() != self.sides.len() {
            return None;
        }
        let mut best = HashMap::<u16, u64>::new();
        let mut rows = Vec::new();
        for group in groups {
            let mut points100 = 0;
            for &i in &group.members {
                let p =
                    u64::from(raw[i]) * u64::from(self.factors[i].0) * u64::from(group.multiplier);
                points100 += p;
                self.stats[i].games += 1;
                self.stats[i].raw += u64::from(raw[i]);
                self.stats[i].points100 += p;
            }
            let high = best.entry(group.side).or_default();
            *high = (*high).max(points100);
            rows.push(ResultRow {
                group: group.clone(),
                points100,
                winner: false,
            });
        }
        for row in &mut rows {
            row.winner = row.points100 == best[&row.group.side];
            if row.winner {
                for &i in &row.group.members {
                    self.stats[i].wins += 1;
                }
            }
        }
        rows.sort_by_key(|r| (r.group.side, std::cmp::Reverse(r.points100)));
        self.finished.insert(game);
        self.locked = None;
        Some(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits() {
        for input in ["0.99", "5.01", "1.001", "1.", "-2", "5.0a", "65535", "NaN"] {
            assert!(Factor::parse(input).is_none());
        }
        for s in ["1", "1.0", "1.25", "5.00"] {
            assert!(Factor::parse(s).is_some());
        }
    }
    #[test]
    fn strict_votes() {
        for (n, other, own) in [(2, 1, 2), (3, 2, 3), (4, 3, 3), (5, 3, 4), (10, 7, 7)] {
            assert_eq!(Vote::start(n, 0, 1, Factor(125)).unwrap().needed, other);
            assert_eq!(Vote::start(n, 0, 0, Factor(125)).unwrap().needed, own);
        }
        let mut r = Room::new(vec![100; 5], 0).unwrap();
        assert!(!r.propose(1, 0, Factor(120)));
        assert!(r.propose(0, 0, Factor(120)));
        assert!(!r.vote(0, true));
        r.vote(1, true);
        r.vote(2, true);
        assert_eq!(r.factors()[0], Factor(100));
        r.vote(3, true);
        assert_eq!(r.factors()[0], Factor(120));
        r.propose(0, 3, Factor(125));
        assert!(!r.vote(3, true));
        r.vote(1, true);
        r.vote(2, true);
        assert_eq!(r.factors()[3], Factor(125));
    }
    #[test]
    fn split_ten() {
        let mut r = Room::new([100, 200].repeat(5), 0).unwrap();
        let groups = r.lock(32, Mode::Pairs).unwrap();
        assert_eq!(groups.len(), 6);
        for g in groups {
            assert!(
                g.members
                    .iter()
                    .all(|i| (i % 2 + 1) * 100 == g.side as usize)
            );
        }
        assert_eq!(groups.iter().filter(|g| g.multiplier == 2).count(), 2);
        let rows = r
            .settle(32, &[1000, 1, 999, 2, 997, 4, 993, 8, 985, 16])
            .unwrap();
        for side in [100, 200] {
            assert_eq!(
                rows.iter()
                    .filter(|r| r.winner && r.group.side == side)
                    .count(),
                1
            );
        }
    }
    #[test]
    fn persistent_and_no_double_count() {
        let mut r = Room::new(vec![100; 5], 0).unwrap();
        for i in 0..5 {
            r.propose(0, i, Factor(125));
            for j in 1..5 {
                r.vote(j, true);
            }
        }
        r.lock(1, Mode::Pairs).unwrap();
        assert!(!r.propose(0, 0, Factor(200)));
        assert!(r.remake(1));
        assert!(r.lock(1, Mode::Solo).is_none());
        r.lock(2, Mode::Pairs).unwrap();
        assert!(r.settle(2, &[1; 4]).is_none());
        let rows = r.settle(2, &[1; 5]).unwrap();
        assert!(rows.iter().all(|r| r.winner && r.points100 == 250));
        assert!(r.settle(2, &[1; 5]).is_none());
        r.lock(3, Mode::Solo).unwrap();
        r.settle(3, &[1, 2, 3, 4, 5]).unwrap();
        assert_eq!(r.stats()[4].games, 2);
        assert_eq!(r.stats()[4].wins, 2);
    }
    #[test]
    fn solo_one_player_full_flow() {
        assert!(Room::new(vec![], 0).is_none());
        let mut r = Room::new(vec![100], 0).unwrap();

        // 1-player vote: needed = 2*1/3 + 1 = 1, host auto-yes approves immediately
        let v = Vote::start(1, 0, 0, Factor(150)).unwrap();
        assert_eq!(v.needed, 1);
        assert_eq!(v.eligible_count(), 1);
        assert!(v.approved());

        assert!(r.propose(0, 0, Factor(150)));
        assert!(r.pending_vote().is_none());
        assert_eq!(r.factors()[0], Factor(150));

        // Pairs mode rejected for 1 player, Solo mode creates 1 group x1
        assert!(r.lock(1, Mode::Pairs).is_none());
        let groups = r.lock(1, Mode::Solo).unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].members, vec![0]);
        assert_eq!(groups[0].multiplier, 1);

        // Locked room still blocks factor changes
        assert!(!r.propose(0, 0, Factor(200)));

        // Settle round 1: 40_000 * 1.50 * 1 = 60_000.00 (6_000_000 in hundredths)
        let rows = r.settle(1, &[40_000]).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].winner);
        assert_eq!(rows[0].points100, 6_000_000);
        // No double settlement or relocking same game id
        assert!(r.settle(1, &[40_000]).is_none());
        assert!(r.lock(1, Mode::Solo).is_none());

        // Remake round 2: voided without incrementing stats, factor preserved
        assert!(r.lock(2, Mode::Solo).is_some());
        assert!(r.remake(2));
        assert!(r.lock(2, Mode::Solo).is_none());
        assert_eq!(r.factors()[0], Factor(150));
        assert_eq!(r.stats()[0].games, 1);
        assert_eq!(r.stats()[0].wins, 1);
        assert_eq!(r.stats()[0].raw, 40_000);

        // Settle round 3
        assert!(r.lock(3, Mode::Solo).is_some());
        let rows3 = r.settle(3, &[60_000]).unwrap();
        assert_eq!(rows3[0].points100, 9_000_000);
        assert_eq!(r.stats()[0].games, 2);
        assert_eq!(r.stats()[0].wins, 2);
        assert_eq!(r.stats()[0].raw, 100_000);
    }
}
