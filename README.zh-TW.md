<p align="center">
  <img src="docs/brand/openglance.svg" width="100" height="100" alt="OpenGlance">
</p>

<h1 align="center">OpenGlance</h1>

<p align="center"><strong>在 Mac 上一邊開會一邊提問，下次開會接續討論</strong></p>

[English](README.md) · [简体中文](README.zh-CN.md) · **繁體中文** · [日本語](README.ja.md) · [Español](README.es.md)

OpenGlance 是一款 macOS 會議助理。開會時可以一邊看即時逐字稿，一邊提問。會後點選紀要的時間戳記，就能回到當時的發言。下次只要選取同一個會議系列，就能帶入確認過的摘要。語音辨識和對話模型都能在本機執行，無須註冊 OpenGlance 帳號。

[官網](https://openglance.zczy318.com) · [查看安裝步驟](#setup) · [使用指南](docs/guide.md) · [會議系列](docs/meeting-series.md) · [路線圖](ROADMAP.md) · [發行版本](https://github.com/andrewdeng318/OpenGlance/releases) · [參與貢獻](CONTRIBUTING.md)

**試用名額是 20 人還是 30 人？週五前誰負責彙整意見？** 以下用六次專案週會，示範如何追溯決議與分工。

<p align="center">
  <img src="docs/screenshots/live-zh.png" width="565" alt="浮動視窗顯示即時逐字稿、中英字幕與試用安排的回答">
</p>

> 以下為 `main` 分支的桌面畫面，使用虛構會議及模擬回答。目前的[預覽版](https://github.com/andrewdeng318/OpenGlance/releases/tag/v0.2.0-rc.1)僅提供原始碼，部分功能稍後才加入。要體驗圖中所有功能，請從 `main` 建置。

## 從這次週會接續到下一次

### 會前選擇協助方式

「內部會議」適合隨時提問，「客戶溝通」會提醒你注意問題與可能的承諾，「面試」則可以練習作答。先確認音訊來源、處理方式與是否保留紀要。定期會議只要選一次系列，就能預覽已確認的摘要。

![新建內部會議並帶入系列摘要，使用本機處理](docs/screenshots/start-zh.png)

### 會中對照原話，隨時追問

上方顯示逐字稿，下方是 AI 回答。拖曳分隔線可調整高度。開啟本機中英字幕可對照原文。想針對簡報提問時，先用截圖提問功能核對視窗與接收模型，再決定是否傳送。

### 會後核對決議

儲存並結束後會開啟該場會議紀錄。啟用本機自動紀要後，點選時間戳記即可核對發言。追問時能選擇使用紀要或逐字稿，也能將修改後的紀要存成下次可用的背景資料。

![會議決議、後續工作及連回逐字稿的時間戳記](docs/screenshots/recap-zh.png)

### 跨六次會議找出名額變動

搜尋「桌面版」，勾選兩段相關紀要，再問試用名額有何變動。本機模型會收到問題和所選段落。點選引用即可比較原訂的 20 人與後來確認的 30 人。

![搜尋會議系列並查閱兩項決議各自的來源](docs/screenshots/search-zh.png)

### 把未完成的工作帶到下一次會議

在待辦清單中確認負責人、期限與來源。範例裡，瑪雅要在週五前彙整意見，安裝測試則在等待設備。需要會後信件時可以先產生草稿，核對後自行寄出。

![待辦清單顯示負責人、期限、受阻原因和會議來源](docs/screenshots/tasks-zh.png)

### 試試在會後追問時輸入這些指令

- `/actions` — 整理承諾與受阻項目
- `/followup` — 草擬會後信件
- `/agenda` — 準備下一次討論的議程

<a id="setup"></a>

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
