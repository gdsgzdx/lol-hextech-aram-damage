use aram_probe::rules::{Factor, Mode, Room, Vote};
use std::io::{self, Write};
fn ask(prompt: &str) -> Option<String> {
    print!("{prompt} > ");
    io::stdout().flush().ok()?;
    let mut line = String::new();
    if io::stdin().read_line(&mut line).ok()? == 0 || line.trim() == "q" {
        return None;
    }
    Some(line.trim().to_owned())
}

fn ballot(room: &mut Room, n: usize, args: &[&str]) {
    let Some(target) = args[1]
        .parse::<usize>()
        .ok()
        .filter(|i| (1..=n).contains(i))
        .map(|i| i - 1)
    else {
        println!("席位无效");
        return;
    };
    let Some(factor) = Factor::parse(args[2]) else {
        println!("请输入 1.00 到 5.00，最多两位小数。");
        return;
    };
    let Ok(voters) = args[3..]
        .iter()
        .map(|s| s.parse::<usize>())
        .collect::<Result<Vec<_>, _>>()
    else {
        println!("请填写赞成的席位编号。");
        return;
    };
    if voters.iter().any(|&v| v < 2 || v > n || v == target + 1)
        || (0..voters.len()).any(|i| voters[..i].contains(&voters[i]))
    {
        println!("请排除房主、受益人和重复席位。");
        return;
    }
    let vote = Vote::start(n, 0, target, factor).unwrap();
    if !room.propose(0, target, factor) {
        return;
    }
    for i in 1..n {
        room.vote(i, voters.contains(&(i + 1)));
    }
    let count = 1 + voters.len();
    println!(
        "含房主 {count} 票，至少 {} 票，{}。",
        vote.needed,
        if count >= vote.needed {
            "通过"
        } else {
            "未通过"
        }
    );
}
pub fn run() {
    println!("本地记分 · 单机代录投票 · 名单固定，关闭后清空 · 输入 q 退出");
    println!("房主排第一。十人自定义时先填房主所在方五人，再填另一方五人。");
    let names = loop {
        let Some(s) = ask("输入 1 至 5 个或 10 个昵称，空格分隔") else {
            return;
        };
        let names: Vec<String> = s.split_whitespace().map(str::to_owned).collect();
        if matches!(names.len(), 1..=5 | 10) {
            break names;
        }
    };
    let n = names.len();
    let red_first = if n == 10 {
        match ask("房主在哪一方？红方输入 r，蓝方直接回车") {
            None => return,
            Some(s) => s == "r",
        }
    } else {
        false
    };
    let sides = (0..n)
        .map(|i| if (i < 5) ^ red_first { 100 } else { 200 })
        .collect();
    let mut room = Room::new(sides, 0).unwrap();
    let mut id = 0;
    loop {
        println!("\n席位  昵称  系数  胜场/场次  累计原伤害  场均原伤害");
        for (i, s) in room.stats().iter().enumerate() {
            println!(
                "{}  {}  ×{:.2}  {}/{}  {}  {:.1}",
                i + 1,
                names[i],
                f64::from(room.factors()[i].hundredths()) / 100.,
                s.wins,
                s.games,
                s.raw,
                s.raw as f64 / s.games.max(1) as f64
            );
        }
        if n == 1 {
            println!("单人体验模式：输入 v 1 系数 调整个人系数（例如 v 1 1.25），1/1 立即生效。");
        } else {
            println!(
                "调系数输入 v 席位 系数 其他赞成席位。例如 v 5 1.20 2 3。房主自动赞成，未列出的席位视为未赞成。"
            );
        }
        let prompt = if n == 1 {
            "回车或输入 i 开始单人个人赛，或输入 v 1 系数 调整系数"
        } else {
            "回车随机组队，输入 i 个人赛，或输入投票结果"
        };
        let Some(line) = ask(prompt) else {
            return;
        };
        let args: Vec<_> = line.split_whitespace().collect();
        let mode = match args.as_slice() {
            ["v", _, _, ..] => {
                ballot(&mut room, n, &args);
                continue;
            }
            [] if n == 1 => Mode::Solo,
            [] => Mode::Pairs,
            ["i"] => Mode::Solo,
            _ => {
                println!("命令无效");
                continue;
            }
        };
        id += 1;
        let Some(groups) = room.lock(id, mode) else {
            id -= 1;
            println!("分组模式至少需要 2 人，当前 1 人请使用个人赛");
            continue;
        };
        println!("第 {id} 局已锁定");
        for g in groups {
            let mates = g
                .members
                .iter()
                .map(|&i| format!("{}号 {}", i + 1, names[i]))
                .collect::<Vec<_>>()
                .join(" + ");
            println!(
                "{}  {}  ×{}",
                if g.side == 200 { "红方" } else { "蓝方" },
                mates,
                g.multiplier
            );
        }
        println!("按此顺序录入伤害  {}", names.join("  "));
        loop {
            let Some(line) = ask("输入对英雄伤害，用空格分隔。重开输入 r") else {
                return;
            };
            if line == "r" {
                room.remake(id);
                println!("本局作废");
                break;
            }
            if let Ok(raw) = line
                .split_whitespace()
                .map(str::parse::<u32>)
                .collect::<Result<Vec<_>, _>>()
                && let Some(rows) = room.settle(id, &raw)
            {
                super::report(&room, &raw, rows);
                break;
            }
            println!("需要 {n} 个非负整数。");
        }
    }
}
