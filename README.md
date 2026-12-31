<p align="center">
  <img src="docs/brand/openglance.svg" width="100" height="100" alt="OpenGlance">
</p>

<h1 align="center">OpenGlance</h1>

<p align="center"><strong>Local-first meeting notes and live answers for macOS</strong></p>

**English** · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [Español](README.es.md)

OpenGlance is a meeting assistant for macOS. Ask questions alongside a live transcript, check decisions against what people said, and bring a short project brief to the next call. You can run speech recognition and chat locally with your own models. No OpenGlance account required.

[Website](https://openglance.zczy318.com) · [Read the setup steps](#setup) · [User guide](docs/guide.md) · [Meeting series](docs/meeting-series.md) · [Roadmap](ROADMAP.md) · [Releases](https://github.com/andrewdeng318/OpenGlance/releases) · [Contribute](CONTRIBUTING.md)

**Is the pilot for 20 people or 30? Who’s collecting feedback by Friday?** Follow one project through six weekly meetings to see how the team found the answers.

<p align="center">
  <img src="docs/screenshots/live-en.png" width="565" alt="Live transcript, English and Chinese captions and an answer about the pilot">
</p>

> These screenshots use fictional meetings and simulated answers in the desktop app on `main`. The [source-only preview](https://github.com/andrewdeng318/OpenGlance/releases/tag/v0.2.0-rc.1) predates some of these features. Build from `main` to try everything shown here.

## A project from one meeting to the next

### Choose how the assistant should help

Pick **Internal meeting** for on-demand answers, **Client meeting** to flag questions and possible commitments, or **Interview** to practice answering questions. Review the audio source and decide whether to save notes. For recurring meetings, choose one series and inspect its approved brief.

![Internal meeting with local processing and an approved series brief](docs/screenshots/start-en.png)

### Follow the conversation in the overlay

The transcript stays above the answer. Drag the divider to give either pane more room. Switch on **Local captions** for English and Chinese, or keep only the original speech. To ask about a slide, use **Snap Ask**, check the captured window and destination, then decide whether to send it.

### Check decisions against the original words

**Save & End** opens the saved meeting. With local automatic notes enabled, review the summary and click a timestamp to check the original words. Choose notes or transcript for a follow-up. You can edit the recap before turning it into a reusable context pack.

![Saved meeting with decisions, next steps and links to the transcript](docs/screenshots/recap-en.png)

### Search across the whole series

In **Search & ask**, search for *desktop*, select the two relevant excerpts and ask how the pilot changed. The local model sees your question and selected excerpts. Click a citation to compare the original 20-person plan with the later 30-person decision.

![Local search across six meetings with references to both decisions](docs/screenshots/search-en.png)

### Bring unfinished work to the next call

In **Actions**, check the owner, deadline and source of each commitment. Here, feedback is due Friday and a separate installation check is waiting for a device. Review a follow-up draft before sharing it. OpenGlance does not send email.

![Action list showing a blocked task, an owner, a deadline and evidence](docs/screenshots/tasks-en.png)

### Try these in **Ask about this meeting**

- `/actions` — List commitments and blockers
- `/followup` — Draft a follow-up email
- `/agenda` — Prepare the next discussion

<a id="setup"></a>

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
