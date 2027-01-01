<p align="center">
  <img src="docs/brand/openglance.svg" width="100" height="100" alt="OpenGlance">
</p>

<h1 align="center">OpenGlance</h1>

<p align="center"><strong>Mac で会議中の質問に答え、次の打ち合わせに議論を引き継ぐ</strong></p>

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · **日本語** · [Español](README.es.md)

OpenGlance は macOS 用の会議アシスタントです。会話を文字で追いながらその場で質問し、会議後は議事録の時刻から元の発言を確認できます。次回は会議シリーズを一つ選ぶだけで、確認済みの要約を引き継げます。音声認識と対話モデルはどちらもローカルで実行でき、OpenGlance のアカウントは不要です。

[公式サイト](https://openglance.zczy318.com) · [セットアップ手順へ](#setup) · [使い方](docs/guide.md) · [会議シリーズ](docs/meeting-series.md) · [ロードマップ](ROADMAP.md) · [リリース](https://github.com/andrewdeng318/OpenGlance/releases) · [開発に参加](CONTRIBUTING.md)

**試験導入は 20 人、それとも 30 人？ 金曜までに誰が感想を集める？** 6 回の定例会を例に、決定の経緯と担当者をたどります。

<p align="center">
  <img src="docs/screenshots/live-en.png" width="565" alt="英語と中国語の字幕、試験導入についての回答を表示したフローティングウィンドウ">
</p>

> 画面は `main` ブランチのアプリに架空の会議と回答例を表示したものです。[プレビュー版](https://github.com/andrewdeng318/OpenGlance/releases/tag/v0.2.0-rc.1)はソースコードのみで、一部の機能は公開後に追加されました。すべての機能を試すには `main` からビルドしてください。

## 定例会を次の会議につなげる

### 会議に合ったテンプレートを選ぶ

必要なときだけ質問するなら **Internal meeting**、顧客からの質問や約束の確認には **Client meeting**、面接練習には **Interview** を選びます。入力元と保存方法を確認し、定例会ならシリーズから承認済みの要約を読み込みます。

![ローカル処理とシリーズの要約を選んだ社内会議の設定](docs/screenshots/start-en.png)

### 会話を追いながら質問する

上に文字起こし、下に AI の回答が表示されます。境界線をドラッグして高さを調整できます。**Local captions** で英語と中国語を並べて表示できます。スライドについて質問するときは **Snap Ask** で対象のウィンドウと送信先を確認してから送ります。

### 元の発言から決定内容を確かめる

**Save & End** で保存した会議が開きます。ローカルの自動要約を有効にすれば、議事録の時刻から元の発言に移動できます。議事録か文字起こしを選んで追加の質問をしたり、編集した要約を次回の参考資料にしたりできます。

![決定事項、次の作業、文字起こしへのリンクがある議事録](docs/screenshots/recap-en.png)

### 6 回の会議をまとめて検索する

**Search & ask** で「desktop」を検索し、該当する 2 件を選んで人数の変更を質問します。ローカルモデルに渡るのは質問と選んだ箇所です。引用から当初の 20 人案と、その後の 30 人案を比較できます。

![二つの決定の根拠を示す会議シリーズの検索結果](docs/screenshots/search-en.png)

### 未完了の作業を引き継ぐ

**Actions** で担当者、期限、根拠を確認します。例では Maya が金曜までに感想を集め、別のインストール確認は端末待ちです。フォローアップメールは下書きまでなので、確認してから自分で送れます。

![担当者と期限、作業が止まっている理由、出典を表示したタスク一覧](docs/screenshots/tasks-en.png)

### **Ask about this meeting** で使えるコマンド

- `/actions` — 約束と障害を整理する
- `/followup` — フォローアップメールを下書きする
- `/agenda` — 次回の議題を準備する

<a id="setup"></a>

## ソースから起動する

macOS 13 以降、Xcode コマンドラインツール、Rust 1.94 以降、Node.js 24、pnpm 11.0.3 が必要です。開発中のため、音声認識とチャットのモデルは別途設定してください。

```sh
git clone https://github.com/andrewdeng318/OpenGlance.git
cd OpenGlance
pnpm install --frozen-lockfile
pnpm tauri dev
```

## 初めての会議

1. 「Models & Audio」で音声認識とチャットのモデルを設定します。ローカルで使う場合は OpenAI 互換のサービスを起動し、ループバックアドレスとモデル ID を入力して接続を確認します。
2. 「New meeting」でテンプレートを選び、入力元を確認します。必要なマイクやシステム音声の権限を許可し、参加者の同意を得てから開始します。
3. 「Save & End」で文字起こしを開きます。次回の会議で使う前に議事録を確認してください。

> ローカルモードではループバック接続を使います。サービスが外部にリクエストを転送するか確認してください。クラウドとハイブリッドでは選択した内容が指定先に送られる場合があります。記録は端末に保存し、JSON と Markdown に書き出せます。画面共有前に表示範囲を確認してください。

---

Tauri 2 と Rust で開発しています。[設計](docs/architecture.md)、[テスト手順](docs/guide.md#build-and-test-locally)、[リリース手順](docs/releasing.md)をご覧ください。

デスクトップ版のコアは [MIT ライセンス](LICENSE) です。名称とロゴには[商標ポリシー](TRADEMARKS.md)が適用されます。
