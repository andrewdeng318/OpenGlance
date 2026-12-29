<p align="center">
  <img src="docs/brand/openglance.svg" width="100" height="100" alt="OpenGlance">
</p>

<h1 align="center">OpenGlance</h1>

<p align="center"><strong>在 Mac 上边开会边提问，下次开会接着聊</strong></p>

[English](README.md) · **简体中文** · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [Español](README.es.md)

OpenGlance 是一款优先在本地处理的会议助手。浮窗上半部分显示实时转写，下半部分显示 AI 回答。会后可以把同一项目的多次会议整理成一份简报。无需注册。

[使用指南](docs/guide.md) · [会议系列](docs/meeting-series.md) · [版本发布](https://github.com/andrewdeng318/OpenGlance/releases) · [参与贡献](CONTRIBUTING.md)

### 用一次项目周会试试

- **会中**，问一句“上线范围和上周相比有什么变化？”，等回答时仍能看到实时转写。
- **会后**，从纪要里的引用回看原话。输入 `/actions`，整理谁承诺了什么。
- **下次开会前**，只选一次会议系列。核对简报后，输入 `/agenda 上线风险` 起草议程，自行决定带入哪些背景。

## 从源码运行

需要 macOS 13 或更高版本、Xcode 命令行工具、Rust 1.94 或更高版本、Node.js 24 和 pnpm 11.0.3。项目仍在开发，语音识别和对话模型需另行配置。

```sh
git clone https://github.com/andrewdeng318/OpenGlance.git
cd OpenGlance
pnpm install --frozen-lockfile
pnpm tauri dev
```

## 第一次使用

1. 在「模型与音频」中配置语音识别和对话模型。本地模式使用兼容 OpenAI 接口的服务，填写本机回环地址和模型 ID，测试连接。
2. 点击「新建会议」，选择模板，核对输入来源。按需授权麦克风或系统音频，征得参会人同意后再开始。
3. 点击「保存并结束」查看文字记录。核对纪要，再决定是否用于后续会议。

> 本地模式连接本机端点，请确认所用服务是否转发请求。云端和混合模式可能向指定服务商发送所选内容。会议默认保存在本地，可导出 JSON 和 Markdown。共享屏幕前请检查实际可见范围。

---

基于 Tauri 2 和 Rust 构建。参阅[架构设计](docs/architecture.md)、[开发检查](docs/guide.md#build-and-test-locally)与[发布流程](docs/releasing.md)。

桌面核心采用 [MIT 许可](LICENSE)，名称和标志适用[商标政策](TRADEMARKS.md)。
