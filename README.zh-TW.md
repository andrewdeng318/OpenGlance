<p align="center">
  <img src="docs/brand/openglance.svg" width="100" height="100" alt="OpenGlance">
</p>

<h1 align="center">OpenGlance</h1>

<p align="center"><strong>在 Mac 上一邊開會一邊提問，下次開會接續討論</strong></p>

[English](README.md) · [简体中文](README.zh-CN.md) · **繁體中文** · [日本語](README.ja.md) · [Español](README.es.md)

OpenGlance 是一款優先在本機處理的會議助理。浮動視窗上方顯示即時逐字稿，下方顯示 AI 回答。會後可把同一專案的多場會議整理成一份摘要。無須註冊。

[使用指南](docs/guide.md) · [會議系列](docs/meeting-series.md) · [發行版本](https://github.com/andrewdeng318/OpenGlance/releases) · [參與貢獻](CONTRIBUTING.md)

### 用專案週會試試看

- **會議中**，詢問「這次上線範圍和上週有什麼不同？」等待回答時仍能閱讀逐字稿。
- **會議後**，從摘要中的引用查看原話。輸入 `/actions` 整理待辦事項。
- **下次開會前**，選取會議系列，確認摘要後輸入 `/agenda 上線風險` 草擬議程。由你決定要帶入哪些背景資料。

## 從原始碼執行

需要 macOS 13 以上版本、Xcode 命令列工具、Rust 1.94 以上版本、Node.js 24 和 pnpm 11.0.3。專案仍在開發，語音辨識與對話模型需另行設定。

```sh
git clone https://github.com/andrewdeng318/OpenGlance.git
cd OpenGlance
pnpm install --frozen-lockfile
pnpm tauri dev
```

## 第一次使用

1. 在「Models & Audio」設定語音辨識與對話模型。本機模式使用相容於 OpenAI API 的服務，填入本機回環位址和模型 ID，再測試連線。
2. 按下「New meeting」，選擇範本並確認音訊來源。依需要授權麥克風或系統音訊，取得與會者同意後再開始。
3. 按下「Save & End」查看文字紀錄。確認摘要，再決定是否在下次會議使用。

> 本機模式連線至本機端點，請確認服務是否轉送請求。雲端及混合模式可能將所選內容傳給指定的服務商。會議紀錄儲存在本機，可匯出 JSON 和 Markdown。分享螢幕前請確認可見範圍。

---

以 Tauri 2 和 Rust 建置。參閱[架構](docs/architecture.md)、[開發檢查](docs/guide.md#build-and-test-locally)和[發行流程](docs/releasing.md)。

桌面核心採用 [MIT 授權](LICENSE)，名稱和標誌適用[商標政策](TRADEMARKS.md)。
