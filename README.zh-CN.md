<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/res-producer-dark.svg">
    <img src="docs/media/res-producer-light.svg" width="370" alt="RES Producer — Record. Edit. Stream.">
  </picture>
</p>

<p align="center">
  <a href="https://cplymill.github.io/RES-Producer/">产品导览</a> ·
  <a href="docs/using-res-producer.md">用户指南</a> ·
  <a href="docs/studio.md">直播指南</a> ·
  <a href="docs/avatar-v1.md">制作虚拟形象</a> ·
  <a href="docs/lexicon.md">自定义界面用语</a> ·
  <a href="README.md" lang="en">English</a>
</p>

# RES Producer Windows 版

**在同一个 Windows 应用中录制、剪辑和直播。** 你可以录制屏幕、剪辑视频，或同时在 YouTube 和 Twitch 直播。直播时可在本地保存 MP4，切换到自带音频的休息视频，并将摄像头画面或虚拟形象放在画面中的任意位置。

> **为什么 GitHub 显示“commits behind”？** 本仓库最初从 Recordly 派生。如今 RES Producer 独立开发，Windows 应用和安装程序均已用 Rust 重写。这个数字统计的是 Recordly 分支中本分支未包含的提交。请到 [RES Producer 发布页](https://github.com/cplymill/RES-Producer/releases)查看本应用的更新。

**[下载 Windows x64 版 Preview 13](https://github.com/cplymill/RES-Producer/releases/download/v2.0.0-preview.13/RESProducer-2.0.0-preview.13-windows-x64.exe)** · [发行说明和 SHA-256](https://github.com/cplymill/RES-Producer/releases/tag/v2.0.0-preview.13) · [Preview 13 源码 ZIP](https://github.com/cplymill/RES-Producer/releases/download/v2.0.0-preview.13/RESProducer-2.0.0-preview.13-source.zip)

**RES Producer** 安装程序大小为 52.9 MB，未经数字签名，内含直播工作室、快速录制和视频编辑器。如果你使用的是 Preview 7 或更早版本，请手动运行一次此安装程序以恢复自动更新检查。

[RES Producer 用户指南（英文）](docs/using-res-producer.md) · [查找录制文件](docs/using-res-producer.md#find-or-change-the-recordings-folder) · [从旧版升级](docs/using-res-producer.md#install-or-upgrade-res-producer)

**[当前源码](studio/README.md#build)** · Preview 14 引入了 `.resproj` 项目格式，Preview 15 增加了[自定义直播片尾](docs/studio.md#finish-a-stream)。打开「设置 → 关于和更新」可以查看已安装的版本。

[![工作室预览中的落日和左下角的 Orbit，右侧有混音器和两个直播平台，下方有五个场景](docs/media/native-studio.png)](docs/media/native-studio.png)

**Preview 13 新功能** · 在直播工作室或快速录制中按 **Ctrl+P** 即可打开[内置提词器](docs/using-res-producer.md#read-from-the-built-in-teleprompter)。按**空格键**可以排练，也可以开启**跟随录制或直播**，让文稿在开始录制或直播时自动滚动。

## 录制合成画面，或保留独立轨道

| 入口 | 适用场景 | 录制或导出结果 |
| --- | --- | --- |
| [直播工作室](docs/studio.md) | 直播、演示或录下观众看到的画面 | 合成画面和混合后的立体声音轨。可分别控制录制和直播。 |
| [快速录制](docs/using-res-producer.md#record-a-screen-or-window) | 录制后再调整旁白、电脑声音或摄像头位置 | 屏幕视频 MP4 和独立的配套文件。请把它们放在一起。 |
| [视频编辑器](docs/using-res-producer.md#edit-a-take) | 剪辑录制内容、导入视频或继续编辑已保存的项目 | 在单独的图层上追加视频，移动和修剪片段，调整速度和缩放，添加字幕或旁白，导出 MP4 或 GIF。 |

[在末尾追加视频](docs/using-res-producer.md#add-another-video-at-the-end) · [剪辑后消除空隙](docs/using-res-producer.md#move-a-trimmed-clip-to-the-start)

![快速录制工具栏中的捕获来源、声音、麦克风、摄像头和倒计时](docs/media/native-quick.png)

[![视频编辑器中的分段视频、字幕轨道、缩放和旁白控件](docs/media/native-editor.png)](docs/media/native-editor.png)

## 设置直播

- **同时推流。** 选择 [YouTube、Twitch 或两个平台](docs/studio.md#stream-to-youtube-or-twitch)。开播前可以先在本地检查画面和声音。只有你主动选择保存时，推流密钥才会写入 Windows 凭据管理器。
- **在 Preview 15 中结束直播。** 使用文字、图片或视频设置[片尾](docs/studio.md#finish-a-stream)。直播时按 **F6** 打开确认窗口。开始直播时勾选「同时录制本地副本」即可保存 MP4 文件。
- **自定义开场和休息画面。** 按 **F5** 显示「即将开始」，按 **F4** 显示「稍后回来」。两个场景可分别设置标题、图片或[循环视频](docs/studio.md#set-up-starting-soon-and-be-right-back)。视频可播放自带音频，此时麦克风和电脑声音保持静音。
- **自定义出镜方式。** 拖动摄像头或虚拟形象即可调整位置和大小。可从 20 个内置角色中选择，也可以导入图片或制作包含四种表情的 `.rbm.png` 文件。**Illustrated** 显示绘制的表情，**Live face** 会让观众看到你真实的眼睛和嘴巴。

| [虚拟形象库](docs/avatar-v1.md#try-one-in-a-minute) | [带音频的开场视频](docs/studio.md#set-up-starting-soon-and-be-right-back) |
| --- | --- |
| [![包括 Orbit 和 Miso 在内的 20 个内置角色](docs/media/native-avatars.png)](docs/media/native-avatars.png) | [![工作室播放开场视频，麦克风和电脑声音已静音](docs/media/windows-clip-audio.png)](docs/media/windows-clip-audio.png) |

[制作虚拟形象](docs/avatar-v1.md) · [图文指南 PDF](docs/RES-Producer-Avatar-Guide.pdf) · [Miso 示例文件](docs/media/Miso.rbm.png) · [设置眼睛和嘴巴的位置](docs/media/native-avatar-position.png)

## Rust 重写带来了什么

直播工作室只需对画面和声音编码一次，就能通过独立队列将同一份数据写入本地 MP4，并发送到 YouTube 和 Twitch。视频时钟在独立线程上运行，移动或最小化窗口时录制仍按原来的节奏继续。

原生应用使用 Windows 媒体服务，并可调用兼容的硬件编码器。[Preview 13 的 Windows 安装程序](https://github.com/cplymill/RES-Producer/releases/tag/v2.0.0-preview.13)大小为 52.9 MB，比 [1.6.0 桌面版的 184.5 MB 安装程序](https://github.com/cplymill/RES-Producer/releases/tag/v1.6.0)缩小了约 71%。这是重写应用和调整打包内容共同带来的效果。详见[媒体引擎说明](docs/rust-migration.md#runtime-boundaries)。

- **语言。** 从十种内置语言中选择，或通过「设置 → 语言 → 编辑词表」[修改按钮文字或添加语言](docs/lexicon.md)。
- **项目文件。** 从预览版 14 起，项目保存为 `.resproj` 文件。要导入早期项目，请选择“打开 → 所有文件”，然后另存一份副本。请保留原始媒体和配套文件。
- **本地处理。** 剪辑和字幕生成均在本机完成。下载可选的语音模型后，即可离线生成字幕。

## 在 Windows 上构建

安装适用于 Windows x64 MSVC 的稳定版 Rust、带有 C++ 工具链的 Visual Studio 生成工具和 Windows SDK。在原生工作区根目录运行以下命令。

```powershell
cargo fetch --locked --target x86_64-pc-windows-msvc
cargo test --release --locked --offline
cargo run --release --locked --offline --bin package -- windows
```

安装程序位于 `release/native-<version>/`。[构建和测试](studio/README.md) · [Rust 源码导览与兼容性](docs/rust-migration.md) · [参与贡献](CONTRIBUTING.md)。详细指南为英文。

## 项目历史与许可证

截至 2026 年 12 月 26 日，主要改动包括用 Rust 重写、双平台直播、自定义场景、虚拟形象和可编辑词表。我使用 OpenAI Codex 和其他 AI 工具辅助开发、调试和测试。[AGPL-3.0-only 与历史版权声明](LICENSE.md)
