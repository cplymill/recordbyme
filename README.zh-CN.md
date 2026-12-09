# Record By Me

在 Windows 上录制屏幕、添加旁白，并分别编辑系统声音和麦克风音轨。安装包包含录屏器和编辑器。

**[下载 Windows x64 版](https://github.com/cplymill/recordbyme/releases/latest)** · [首次录制指南（英文）](docs/using-record-by-me.md)

[English](README.md) · [简体中文](README.zh-CN.md)

![Windows 版编辑器中的示例片段、预览区下方的旁白录制按钮和时间线](docs/media/windows-editor.png)

## 开始使用

1. 从发布页下载安装程序并运行。打开 Record By Me，选择要录制的屏幕或窗口，再选择是否录制系统声音和麦克风。
2. 单击录制按钮。停止录制后，在编辑器中回放并剪辑。把播放头移到要开始配音的位置，单击 **Record voice-over**。录音结束后，单击 **Keep take** 保留这段旁白。
3. 按 **Ctrl+S** 保存 `.recordly` 项目。项目会引用原始媒体文件，请保留原始视频以及使用到的音频和摄像头文件，并保持其路径不变。通过 **Export** 导出带声音的 MP4 或无声的 GIF。

## 开发

使用 `npm ci` 安装依赖，使用 `npm run dev` 启动编辑器，使用 `npm run build:win` 构建 Windows 安装程序。我使用 OpenAI Codex 和其他 AI 工具辅助开发、调试和测试。[开发环境与贡献指南（英文）](CONTRIBUTING.md)

## 项目来源与许可证

Record By Me 是 Recordly 的独立分支。Recordly 由 webadderall 创建，并由 Recordly 贡献者共同开发，最初源自 Siddharth Vaddem 的 OpenScreen。本分支增加了 Windows 音频同步修复、旁白录制和独立音轨编辑功能。Record By Me 采用 GNU Affero General Public License v3.0 only，并保留 OpenScreen 原始版权声明及 MIT 许可。[许可证](LICENSE.md) · [Recordly 原版文档与贡献者致谢](https://github.com/webadderallorg/Recordly/tree/v1.4.0)
