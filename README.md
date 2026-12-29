<p align="center">
  <img src="docs/brand/openglance.svg" width="100" height="100" alt="OpenGlance">
</p>

<h1 align="center">OpenGlance</h1>

<p align="center"><strong>Local-first meeting notes and live answers for macOS</strong></p>

**English** · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [Español](README.es.md)

OpenGlance keeps a live transcript above an answer pane while you talk. After the call, turn your notes into a brief for the next meeting. No OpenGlance account required.

[User guide](docs/guide.md) · [Meeting series](docs/meeting-series.md) · [Releases](https://github.com/andrewdeng318/OpenGlance/releases) · [Contribute](CONTRIBUTING.md)

### Try it with a recurring project

- **During a meeting** ask “What changed about the rollout?” Keep reading the transcript while the answer arrives.
- **After the meeting** open the saved notes, check a transcript reference and ask `/actions` for a list of commitments.
- **Before the next meeting** choose the project series once. Review the brief and use `/agenda rollout risks` to draft the discussion. You decide what carries over.

## Run from source

Requires macOS 13 or later, Xcode Command Line Tools, Rust 1.94+, Node.js 24 and pnpm 11.0.3. The app is in development. Model weights are separate.

```sh
git clone https://github.com/andrewdeng318/OpenGlance.git
cd OpenGlance
pnpm install --frozen-lockfile
pnpm tauri dev
```

## Your first meeting

1. Open **Models & Audio**. For local use, start an OpenAI-compatible speech service and a local chat model. Enter their loopback endpoints and model IDs, then test the connections.
2. Open **New meeting**, choose a template and review the inputs. Grant the microphone or system audio permissions needed for those inputs. Start when everyone has agreed.
3. Use **Save & End** to open the saved transcript. Check the notes before using them in another meeting.

> Local mode uses loopback endpoints. Check where your model service forwards requests. Cloud and hybrid modes can send selected content to a provider you configure. Local JSON and optional Markdown exports stay under your control. Screen-share exclusion is best effort.

---

Built with Tauri 2 and Rust. See the [architecture](docs/architecture.md), [development checks](docs/guide.md#build-and-test-locally) and [release process](docs/releasing.md).

[MIT license](LICENSE) for the desktop core · [Trademark policy](TRADEMARKS.md) for the name and logo.
