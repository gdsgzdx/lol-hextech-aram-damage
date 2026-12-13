<div align="center">

<img src="assets/icon.png" width="88" height="88" alt="lol-hextech-aram-damage 图标" />

# lol-hextech-aram-damage

**专为 LOL 大乱斗 / 海克斯大乱斗「伤害局」打造：自动读取组队、2+2+1 随机分组（单人双倍）、>2/3 系数投票、赛后自动算伤害排胜负。**

Rust + Slint 轻量原生桌面端 · 国服免管理员 LCU 同步 · 本机生涯皮肤原画融合 · 零外网依赖

[![CI](https://github.com/gdsgzdx/lol-hextech-aram-damage/actions/workflows/ci.yml/badge.svg)](https://github.com/gdsgzdx/lol-hextech-aram-damage/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/gdsgzdx/lol-hextech-aram-damage?color=D97757)](https://github.com/gdsgzdx/lol-hextech-aram-damage/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-252523)](https://github.com/gdsgzdx/lol-hextech-aram-damage/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-464540)](LICENSE)

[English](README.md) | **简体中文**

</div>

---

## 宣传片预览（1080p · 中文旁白）

<div align="center">
<a href="https://github.com/gdsgzdx/lol-hextech-aram-damage/releases/download/v0.4.0/lol-hextech-aram-damage-promo.mp4">
  <img src="assets/promo-cover.png" alt="点击观看 1080p 中文宣传片（00:53）" width="820" />
</a>
<p><em>点击上方封面观看或下载 53 秒 1080p 高清中文旁白宣传片。</em></p>
</div>

## 实机界面截图

![暖炭灰深色主题 + 真实 LOL 生涯皮肤原画](assets/preview-dark.png)

| 暖羊皮纸浅色主题 + 生涯原画 | 赛后结算 · 双层伤害对比条 |
| :---: | :---: |
| ![暖羊皮纸浅色主题预览](assets/preview-light.png) | ![赛后结算双层伤害对比条预览](assets/preview-settlement.png) |

## 核心特性

- **大厅加人 / 退人 / 换房主全自动无缝同步**：
  - 后台只读监听本机 `127.0.0.1` LCU 大厅状态，好友进房、离房或房主转移时自动更新名单、真实召唤师头像与房主标识，无需手动点击刷新；
  - 房间成员变动时按玩家唯一身份（`puuid` / `summonerId`）完整保留已通过的个人系数与当晚累计战绩；
  - **智能模式切换**：1 人自动进入 `个人赛`（`1/1` 即刻生效）；加人至 `2~5` 人无缝切换为 `2+2+1` 多人分组；10 人红蓝各 5 人自动识别为 `十人自定义` 双边模式。
- **清晰 4 步伤害局工作流**：
  - 顶栏下方实时展示 `1. 大厅自动同步 / 2. 系数投票 / 3. 抽签定组 / 4. 赛后自动结算` 进度脉络；
  - **随机分组洗牌动效**：点击「随机分组 / 重新抽签」触发约 `450 ms` 洗牌动效并锁定权威分组，单人 `×2` 卡片以陶土橙柔光边突出，静止后立即停表确保 `0%` CPU 占用；
  - **底部抽屉式系数与投票面板**：点击玩家行或右侧「调系数」按钮，在舞台底部平滑展开（不整屏变黑打断视线），支持 `1.00 ~ 5.00` 滑块、快捷预设及「单人双倍综合系数」预览，严格执行非目标成员 `> 2/3` 投票规则；
  - **赛后自动采集与双层伤害对比条**：对局结束后自动拉取对英雄伤害（`totalDamageDealtToChampions`）并自动去重与识别重开局；每组下方以同尺度双层对比横条直观展示「原始伤害 vs 系数与单人 `×2` 最终计分」，支持一键复制战绩到剪贴板。
- **双主题高质感界面 + 真实 LOL 生涯皮肤原画融合**：
  - 默认 **暖炭灰深色**（`#262624` 底色 + `#30302E` 半透卡片 + `#D97757` 陶土橙强调色），右上角一键切换 **暖羊皮纸浅色**（`#FAF9F5` 底色 + 实体白卡），并通过 Win32 `DwmSetWindowAttribute` 同步系统标题栏深浅色；
  - 自动只读请求本机 LCU 生涯配置，加载你当前装备的皮肤原画与圆形抗锯齿头像（按最大宽 `1280px` 平滑缩放，仅缓存当前 1 张原画，换肤自动更新），支持 **柔和氛围 / 清晰原画 / 纯色极简** 三档显露度切换。

## 国服免管理员 LCU 双通道只读原理

1. **通道 1（优先）**：读取 `LeagueClient\lockfile`（当文件存在且非空有效时直接使用）。
2. **通道 2（国服 0 字节自动回退）**：当国服 WeGame 启动导致 `lockfile` 为 0 字节时，通过 Windows 内核 API `ProcessCommandLineInformation`（仅申请最低权限 `PROCESS_QUERY_LIMITED_INFORMATION`，**不读取任何进程内存**）从运行中的 `LeagueClientUx.exe` 命令行参数中提取本地端口与一次性会话令牌。
3. **严格安全边界**：
   - 全程仅向本机 `127.0.0.1` 发起只读 HTTPS `GET` 请求，强制禁用系统代理与 HTTP 重定向；
   - 使用内置 [Riot 官方公开根证书](certs/riotgames.pem) 做严格 TLS 校验，绝不修改系统证书库；
   - 会话令牌仅存于内存、`Debug` 输出自动脱敏、对象释放（`Drop`）时主动清零，不落盘、不上传任何玩家数据。

## 实测体积、内存与延迟

以下数据在 Windows 11 连接真实国服客户端、内存中已加载真实 `1215×717` 生涯原画与真实召唤师头像的条件下实测：

| 指标项 | 实测结果 |
| :--- | :--- |
| Release 单文件体积（`aram-desktop.exe`） | 约 `14.1 MB`（单 EXE 开箱即用，无需安装任何运行时） |
| 工作集内存（含生涯原画与真实头像） | 约 `35.95 MB` |
| 私有内存占用 | 约 `13.64 MB` |
| 空闲状态 CPU 占用 | 严格 `0%` |
| 本机 LCU 拉取真实生涯原画（`1215×717`） | `22 ms` |
| 本机 LCU 拉取真实召唤师头像（`300×300`） | `1 ms` |

## 快速开始

### 方式一：直接下载预编译 Windows 可执行文件（推荐）

1. 前往 [v0.4.0 Release 下载页](https://github.com/gdsgzdx/lol-hextech-aram-damage/releases/tag/v0.4.0)，下载 **`aram-desktop.exe`**（可选下载命令行排查工具 **`aram-probe.exe`**）。
2. 直接双击运行 `aram-desktop.exe`（无黑框控制台、内置 09 号极简 ARAM 锋 A 图标）。*（首次打开若弹出 Windows SmartScreen 提示，点「更多信息 → 仍要运行」即可。）*
3. 启动英雄联盟并进入极地大乱斗、海克斯大乱斗或十人自定义大厅，软件将自动同步名单、头像与生涯皮肤原画。

### 方式二：从源码编译

环境要求：稳定版 Rust（Edition 2024）与 Windows MSVC 工具链。

```powershell
git clone https://github.com/gdsgzdx/lol-hextech-aram-damage.git
cd lol-hextech-aram-damage

cargo fmt --check
cargo clippy --release --all-targets -- -D warnings
cargo test --release
cargo build --release
```

编译产物位于 `target\release\aram-desktop.exe` 与 `target\release\aram-probe.exe`。

### 常用命令行参数

```powershell
# 载入 5 人演示数据（展示完整分组、投票与结算，不暴露真实召唤师昵称）
.\aram-desktop.exe --demo

# 以暖羊皮纸浅色主题启动演示
.\aram-desktop.exe --demo --light

# 启动时直接切换到结算页（1）或总榜页（2）
.\aram-desktop.exe --demo --tab 1

# 载入 1 人单排 / 10 人自定义演示
.\aram-desktop.exe --demo-solo
.\aram-desktop.exe --demo-10

# 指定背景原画显露度：0=柔和氛围 / 1=清晰原画 / 2=纯色极简
.\aram-desktop.exe --backdrop-mode 1

# 手动指定 LOL 客户端目录
.\aram-desktop.exe --dir "E:\WeGameApps\英雄联盟\LeagueClient"

# 命令行单次只读自检（检测本地 LCU、生涯原画、召唤师头像）
.\aram-probe.exe --once
.\aram-probe.exe --probe-backdrop
.\aram-probe.exe --probe-avatar
```

## 安全与合规声明

- 本项目为纯粹的**本地只读**桌面计分辅助工具，仅通过本机 `127.0.0.1` LCU 接口读取大厅与赛后对局统计数据；不注入游戏进程、不读写游戏内存、不修改任何客户端文件、不连接任何第三方外网服务器。
- 本项目为开源社区工具，与 Riot Games（拳头游戏）及腾讯游戏无官方关联。*League of Legends*（《英雄联盟》）及相关美术素材的版权与商标均归 Riot Games, Inc. 所有。

## 开源协议

基于 [MIT License](LICENSE) 开源。
