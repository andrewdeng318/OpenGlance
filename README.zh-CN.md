<p align="center">
  <img src="docs/brand/openglance.svg" width="100" height="100" alt="OpenGlance">
</p>

<h1 align="center">OpenGlance</h1>

<p align="center"><strong>在 Mac 上边开会边提问，下次开会接着聊</strong></p>

[English](README.md) · **简体中文** · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [Español](README.es.md)

OpenGlance 是一款 macOS 会议助手。开会时，你可以边看实时转写边提问。散会后，点击纪要里的时间戳就能回到原话。下次开会时，选一次会议系列，就能带上之前核对过的简报。语音识别和对话模型都可以在本机运行，无需注册 OpenGlance 账号。

[官网](https://openglance.zczy318.com) · [查看安装步骤](#setup) · [使用指南](docs/guide.md) · [会议系列](docs/meeting-series.md) · [路线图](ROADMAP.md) · [版本发布](https://github.com/andrewdeng318/OpenGlance/releases) · [参与贡献](CONTRIBUTING.md)

**试点现在是 20 人还是 30 人？周五前谁来收集反馈？** 跟着下面的例子，从会上听到的一句话，找到最后的决定和负责人。

<p align="center">
  <img src="docs/screenshots/live-zh.png" width="565" alt="浮窗上方显示实时转写和中英对照，下方回答试点人数与反馈安排">
</p>

> 截图来自 `main` 分支的桌面界面，使用虚构会议和模拟回答。当前[预发布版](https://github.com/andrewdeng318/OpenGlance/releases/tag/v0.2.0-rc.1)只提供源码，部分功能在发布后才加入。要体验图中全部功能，请从 `main` 构建。

## 用六次周会串起一个项目

### 会前，选好这次需要的帮助

「内部会议」适合按需提问，「客户沟通」会提示对方的问题和可能的承诺，「面试」可以用来练习回答。开始前能确认收音范围、处理方式和是否保存纪要。每次开项目周会，只需选一个系列，就能预览已确认的简报。

![新建内部会议，选择本地处理并带入产品上线评审系列的简报](docs/screenshots/start-zh.png)

### 会中，边看原话边追问

实时转写在上，AI 回答在下。拖动分隔条就能调整两块区域的高度。遇到英文发言，打开「本地双语」即可对照原文。对方讲到某一页幻灯片时，可以点「截图提问」，先核对窗口和接收模型，再决定是否发送。

### 会后，回到原话核对决定

点击「保存并结束」进入会议记录。启用本地自动纪要后，可以点时间戳核对结论，也能选择只用纪要或转写来追问。修改确认后，把纪要转成上下文包，下次继续用。

![带时间戳的会议结论和下一步安排，下方可以继续提问](docs/screenshots/recap-zh.png)

### 跨会议查清试点人数的变化

在「搜索与提问」里搜“桌面版”，勾选相关的两段纪要，再问“试点人数有什么变化？”本地模型会收到问题和所选片段。点开引用就能分别查到最初的 20 人方案和后来确认的 30 人方案。

![跨会议搜索桌面版试点，回答分别标注最初方案和新决定的来源](docs/screenshots/search-zh.png)

### 把没做完的事带到下一场会

在「待办」里核对负责人、截止日期和来源。这个例子中，玛雅要在周五前收集反馈，另一项安装检查还在等测试设备。需要发会后邮件时，可以先生成草稿，核对后自行发送。

![待办列表同时展示负责人、截止日期、阻塞原因和会议来源](docs/screenshots/tasks-zh.png)

### 在「追问这场会议」里试试这些指令

- `/actions` — 整理承诺与阻塞项
- `/followup` — 起草会后邮件
- `/agenda` — 准备下次会议的讨论提纲

<a id="setup"></a>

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
