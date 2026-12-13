mod manual;
mod monitor;
use aram_probe::rules::{Factor, Mode, Room};
use std::path::PathBuf;

fn demo(n: usize) {
    println!("离线演示 · {n} 人 · 模拟数据，未连接游戏");
    let sides = (0..n).map(|i| if i < 5 { 100 } else { 200 }).collect();
    let mut room = Room::new(sides, 0).unwrap();
    room.propose(0, 0, Factor::parse("1.20").unwrap());
    for i in 1..n {
        room.vote(i, true);
    }
    println!(
        "房主 1 号为自己申请 ×1.20，含房主共 {} 票赞成后通过。",
        2 * n / 3 + 1
    );
    let raw = &[
        60000, 42000, 76000, 62000, 85000, 51000, 90000, 41000, 80000, 54000,
    ][..n];
    room.lock(1, Mode::Pairs).unwrap();
    let rows = room.settle(1, raw).unwrap();
    report(&room, raw, rows);
}
fn report(room: &Room, raw: &[u32], rows: Vec<aram_probe::rules::ResultRow>) {
    for row in rows {
        let names = row
            .group
            .members
            .iter()
            .map(|&i| {
                format!(
                    "{} 号 {} × {:.2}",
                    i + 1,
                    raw[i],
                    f64::from(room.factors()[i].hundredths()) / 100.0
                )
            })
            .collect::<Vec<_>>()
            .join(" + ");
        println!(
            "{}  {}  ({}) × {} = {}.{:02}",
            if row.group.side == 100 {
                "蓝方"
            } else {
                "红方"
            },
            if row.winner { "胜出" } else { "    " },
            names,
            row.group.multiplier,
            row.points100 / 100,
            row.points100 % 100
        );
    }
}
fn main() {
    let mut args = std::env::args_os().skip(1);
    let mut once = false;
    let mut dir: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--demo") => {
                demo(5);
                demo(10);
                return;
            }
            Some("--manual") => {
                manual::run();
                return;
            }
            Some("--once") => once = true,
            Some("--probe-avatar") => {
                match aram_probe::lcu_service::probe_current_avatar_once(dir) {
                    Ok(info) => {
                        println!(
                            "本地 LCU 真实头像实测成功：profileIconId={} | 原始字节={} B | 原图={}x{} | 解码={}x{} | 耗时={} ms",
                            info.profile_icon_id,
                            info.raw_bytes,
                            info.source_width,
                            info.source_height,
                            info.decoded_width,
                            info.decoded_height,
                            info.fetch_ms
                        );
                    }
                    Err(e) => {
                        eprintln!("本地 LCU 头像探测失败：{e}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            Some("--probe-backdrop") => {
                match aram_probe::lcu_service::probe_profile_backdrop_once(dir) {
                    Ok(info) => {
                        println!(
                            "本地 LCU 生涯原画实测成功：backgroundSkinId={} | 皮肤名={} | 原始字节={} B | 原图={}x{} | 解码={}x{} | 耗时={} ms",
                            info.skin_id,
                            info.skin_name.as_deref().unwrap_or("未命名皮肤"),
                            info.raw_bytes,
                            info.source_width,
                            info.source_height,
                            info.decoded_width,
                            info.decoded_height,
                            info.fetch_ms
                        );
                    }
                    Err(e) => {
                        eprintln!("本地 LCU 生涯原画探测失败：{e}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            Some("--dir") => {
                if let Some(path) = args.next() {
                    dir = Some(PathBuf::from(path));
                } else {
                    eprintln!("请指定 LeagueClient.exe 所在目录");
                    return;
                }
            }
            _ => {
                println!("aram-probe.exe [--demo | --manual | --once | --dir <LeagueClient 目录>]");
                return;
            }
        }
    }
    monitor::run(dir, once);
}
