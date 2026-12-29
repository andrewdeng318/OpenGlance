<p align="center">
  <img src="docs/brand/openglance.svg" width="100" height="100" alt="OpenGlance">
</p>

<h1 align="center">OpenGlance</h1>

<p align="center"><strong>Mac で会議中の質問に答え、次の打ち合わせに議論を引き継ぐ</strong></p>

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · **日本語** · [Español](README.es.md)

OpenGlance はローカル処理を優先する会議アシスタントです。フローティングウインドウの上に文字起こし、下に AI の回答を表示します。複数の会議を一つのシリーズにまとめて、次回の準備に使えます。アカウント登録は不要です。

[使い方](docs/guide.md) · [会議シリーズ](docs/meeting-series.md) · [リリース](https://github.com/andrewdeng318/OpenGlance/releases) · [開発に参加](CONTRIBUTING.md)

### 週次のプロジェクト会議で使う

- **会議中**に「先週からリリースの対象範囲はどう変わった？」と質問します。回答を待つ間も文字起こしを読めます。
- **会議後**は議事録の引用から発言を確認し、`/actions` で対応事項を整理します。
- **次回の会議前**にシリーズを選び、要点を確認します。`/agenda リリースのリスク` で議題の下書きを作成できます。引き継ぐ情報は自分で選びます。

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
