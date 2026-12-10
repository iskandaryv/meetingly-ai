<p align="center"><b>Sponsored by <a href="https://aiprimetech.io">AI Prime Tech</a></b>: 低価格の Claude API と Codex API を利用できる AI API ゲートウェイ。Claude Code、Codex CLI、GPT モデルを 1 つのキーで使えます。</p>

<div align="center">

<img src="docs/logo.png" width="84" alt="Meetingly logo" />

# Meetingly: オープンソースの AI 面接アシスタント兼ミーティング副操縦士

**相手がまだ質問している間に、答えを。**

Meetinglyは、Windows、macOS、Linuxで利用できる、採用面接やライブ会議向けの無料オープンソースAIアシスタントです。Zoom、Google Meet、Microsoft Teamsなどの通話を聞き取り、自分のコンピューター上で文字起こしし、質問された瞬間に回答を画面に表示します。無料プラン（週50件の回答、カード不要）を利用するか、自分のOpenAI、OpenRouter、Ollamaキーを使用できます。Cluely、Interview Coder、Final Round AI、LockedIn AI、Parakeet AIの無料代替ツールです。

<p align="center"><!-- languages --><a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.ru.md">Русский</a> · <a href="README.es.md">Español</a> · <a href="README.pt-BR.md">Português</a> · <b>日本語</b> · <a href="README.ko.md">한국어</a></p>

<a href="https://meetinglyai.com/download/Meetingly-Setup.exe"><img src="https://img.shields.io/badge/Windows-1c1a17?style=for-the-badge&logo=windows&logoColor=white" alt="Download for Windows" /></a>
&nbsp;
<a href="https://meetinglyai.com/download/Meetingly-mac-arm64.dmg"><img src="https://img.shields.io/badge/macOS-1c1a17?style=for-the-badge&logo=apple&logoColor=white" alt="Download for macOS (Apple Silicon)" /></a>
&nbsp;
<a href="https://meetinglyai.com/download/Meetingly-linux.AppImage"><img src="https://img.shields.io/badge/Linux-1c1a17?style=for-the-badge&logo=linux&logoColor=white" alt="Download for Linux (AppImage)" /></a>

<sub>その他: <a href="https://meetinglyai.com/download/Meetingly-mac-x64.dmg">Intel Mac</a> · <a href="https://meetinglyai.com/download/Meetingly-linux.deb">Debian / Ubuntu (.deb)</a> · <a href="https://meetinglyai.com/download/Meetingly.exe">Windows portable</a> · <a href="https://meetinglyai.com">meetinglyai.com</a></sub>

![License](https://img.shields.io/badge/license-Apache_2.0-blue)
![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-555)
![Speech recognition](https://img.shields.io/badge/speech_recognition-on--device-8a5cf6)
![Languages](https://img.shields.io/badge/languages-28-0a7ea4)
![Own key](https://img.shields.io/badge/own_API_key-OpenAI%20%7C%20OpenRouter%20%7C%20Ollama-2ea44f)

<img src="docs/demo.gif" width="880" alt="Meetingly answering interview questions as they are asked, with suggested questions on the left" />

</div>

## 実用ガイド

[はじめに](https://meetinglyai.com/blog/ai-meeting-assistant-without-bot/) · [ローカルとクラウドのデータフロー](https://meetinglyai.com/blog/local-vs-cloud-transcription/) · [Ollama のセットアップ](https://meetinglyai.com/blog/meetingly-ollama-setup/) · [議事録テンプレート](https://meetinglyai.com/blog/meeting-notes-template/)

## 機能

- **すぐに、本当の答えを。** 相手に何か聞かれたら、*Answer* を押す（または Pro の自動回答に任せる）だけです。言える答えを太字で1行、その後に話を広げるための要点をいくつか表示します。コーチングも、「…に触れてもよいでしょう」といった提案もありません。
- **質問の提案。** サイド列が会話を追い、ワンクリックで使える質問を提示します。たった今聞かれた質問、出てきた用語、次に来そうな質問です。
- **コンピューター上で音声認識。** NVIDIA Nemotronが、話している内容を28言語でローカル文字起こしします。文が終わると、2つ目のモデルがより正確に書き直します。ヨーロッパの20言語にはParakeet Ultra、中国語、日本語、韓国語、ベトナム語にはQwen3-ASRを使用します。オプションのクラウド文字起こしでは、代わりに音声をDeepgramへ送信します。
- **自分と相手を分けて表示。** 自分のマイクと通話音声を別々に文字起こしするので、チャットのように読めます。
- **画面分析。** ワンクリックで画面上の内容（コーディング課題、スライド、質問）を読み取り、回答します。
- **画面共有コンテンツの保護。** Windows と macOS では OS の保護機能を使います。一部のキャプチャ方法ではウィンドウが含まれる場合があります。Linux には同等の保護はありません。
- **会議レポート。** 各会議の終了時に、要約、決定事項、アクション項目、フォローアップを作成します。
- **文字起こしはテキストファイルに保存。** すべてのセッションは、発言ごとに You と Them を付けたプレーンな .txt ファイルとして *Documents/Meetingly* に保存されます。Meetingly は、AIもアカウントも必要ない無料の文字起こしアプリとしても使えます。
- **自分の API キーを使うか、こちらのキーは使わないか。** 無料プランを使うか、Meetingly を OpenAI、OpenRouter、ローカルの Ollama モデル、または任意の OpenAI 互換エンドポイントに向けられます。
- Windows、macOS、Linux で **自動更新** します。通話中には更新しません。

**対応:** Zoom、Google Meet、Microsoft Teams、Slack ハドル、Discord、Webex など、コンピューター上で通話音声を再生するあらゆるアプリ。ボットは会議に参加しません。Meetingly はコンピューターの音声を聞き取ります。

## 主な用途

- **就職面接。** 一度 *Instructions* に貼り付けた履歴書と求人票をもとに、行動面接、技術面接、HR の質問に回答します。
- **コーディング面接。** 画面分析が画面上の課題（LeetCode、HackerRank、CoderPad、Codility、または共有エディタ）を読み取り、方針とコードで回答します。
- **営業・顧客対応の通話。** 顧客が話している最中に質問への回答を出し、終了後に次のステップを含むレポートを作成します。
- **会議・講義。** 28 言語のライブ文字起こし、質問候補、決定事項とアクション項目を含む要約を提供します。

## 2つの使い方

**無料アカウント。** パネルの*無料で登録*をクリックすると、カード不要で週50件のAI回答を利用できます。Instructions（履歴書、求人情報）、設定、会議レポートは[ウェブダッシュボード](https://account.meetinglyai.com)に保存され、すべてのコンピューターに同期されます。

| | Free | Lite | Pro |
|---|---|---|---|
| 料金 | $0 | 月額$9.99 | 月額$19.99 |
| 回答数 | 週50件 | 1日150件 | 1日300件 |
| 自動回答（質問されると回答） | —（Answerを押す） | 含む | 含む |
| 画面分析 | 1日3回 | 1日15回 | 1日50回 |
| リアルタイム提案 | 1日約30分 | 1日約2時間 | 1日約4時間 |
| 会議レポート | 1日1件 | 1日5件 | 1日20件 |
| コンピューター | 1台 | 1台 | 2台 |

[plan page](https://account.meetinglyai.com/dashboard/plan) で、カード、SBP、または暗号資産で支払えます。Meetingly について投稿すると Pro が無料になります。詳しくは [creator reward](https://meetinglyai.com/creators/) をご覧ください。

**自分のキーを使い、アカウント不要。** Meetingly メニュー（時計の横にあるトレイアイコン）を開き、*Use your own API key…* を選び、プロバイダーを選択してキーを貼り付け、モデルを選びます。回答は自分のコンピューターからそのプロバイダーへ直接送られます。Meetingly のサーバーは一切経由せず、制限はプロバイダー側のものだけです。

| プロバイダー | API アドレス | キー |
|---|---|---|
| OpenAI | `https://api.openai.com/v1` | platform.openai.com から |
| OpenRouter | `https://openrouter.ai/api/v1` | openrouter.ai から |
| AI/ML API | `https://api.aimlapi.com/v1` | aimlapi.com から |
| Ollama（完全ローカル） | `http://localhost:11434/v1` | なし |
| OpenAI 互換のもの（LM Studio、vLLM、LiteLLM…） | その `/v1` アドレス | 必要な場合 |

バージョン 1.2.3 では、API キーを保存する前に安全な OS キーチェーンが必要です。安全なストレージが利用可能になると既存の平文キーは移行されます。キーチェーンが利用できなくても保存済み設定は消去されません。画面分析には画像を受け付けるモデルが必要です。

## Meetingly vs Cluely、Pluely、Interview Coder、Final Round AI、LockedIn AI、Parakeet AI

| | **Meetingly** | Cluely | Pluely | Interview Coder | Final Round AI | LockedIn AI | Parakeet AI |
|---|---|---|---|---|---|---|---|
| 料金 | **無料**、Lite 月額$9.99、Pro 月額$19.99 | 無料プラン、Pro 月額$19.99 | 独自キーなら無料、Pro 月額$15～、買い切り$120 | 月額$299または買い切り$799 | Pro 月額$25～ | 月額$54.99、または3か月ごとの請求で月額$39.99 | 月額€129.90、またはクレジット制 |
| 自分のキーなしで使える無料AI回答 | **週50件** | "AI回答に制限あり" | — | なし：AIにはサブスクリプションが必要 | なし：ライブセッションにはProが必要 | — | 10分間のセッション1回 |
| 画面共有から非表示 | **全プラン。OS とキャプチャ方法の制限あり** | Pro + Undetectability のみ、$149.99 / 月 | 全プラン | 全プラン | Pro | — | 有料プラン |
| Linux | **AppImage and .deb** | — | .deb | — | — | — | Chrome のみ |
| オープンソース | **Apache-2.0** | — | GPL-3.0 | — | — | — | — |
| 自分の API キーを使用 | **OpenAI, OpenRouter, Ollama…** | — | はい | — | — | — | — |
| 自分のコンピューター上で音声認識 | **はい、28 言語** | — | — | — | — | — | — |

<sub>各製品の公式サイト（<a href="https://cluely.com/pricing">cluely.com/pricing</a>, <a href="https://pluely.com/pricing">pluely.com/pricing</a>, <a href="https://www.interviewcoder.co">interviewcoder.co</a>, <a href="https://www.finalroundai.com/pricing">finalroundai.com/pricing</a>, <a href="https://www.lockedinai.com/pricing">lockedinai.com/pricing</a>, <a href="https://www.parakeet-ai.com/pricing">parakeet-ai.com/pricing</a>）より、2026 年 10 月 5〜11 日。— は記載がないことを意味します。</sub>

<div align="center">
<img src="docs/transcript.jpg" width="720" alt="Live transcript with You and Them separated, and suggested questions" />
</div>

## 仕組み

```mermaid
flowchart LR
  A["Microphone + call audio"] -->|"Local transcription (default)"| B["On-device speech model"]
  A -->|"Cloud transcription selected"| H["Meetingly relay → Deepgram"]
  B --> C["Live transcript"]
  H --> C
  C -->|"Hosted answers"| F["Meetingly relay + AI provider"]
  C -->|"Own-model answers"| G["Your endpoint: local or cloud"]
  F --> D["Answers, suggestions and reports"]
  G --> D
  C -.->|"When account is connected"| S["Account sync"]
```

ローカル文字起こしを選択すると、音声はコンピューター上で処理されます。クラウド文字起こしを選択すると、音声はリレー経由でDeepgramへ送信されます。AIの回答には、関連する文字起こしテキスト、質問、要求されたスクリーンショットが使用され、ホスト型リレー／プロバイダー経由、または独自のエンドポイント経由で直接処理されます。接続済みアカウントの同期には別のデータ経路が使用されます。

## インストール時の注意

インストーラーはまだコード署名されていないため、初回起動時に一度だけ確認が表示されます。

- **Windows:** SmartScreen でアプリが認識されないと表示されます。*More info* をクリックし、次に *Run anyway* をクリックしてください。
- **macOS:** システム設定 → プライバシーとセキュリティを開き、*Open Anyway* をクリックしてください。自動更新できるよう、アプリは Applications に置いてください。
- **Linux:** `chmod +x Meetingly-linux.AppImage` を実行して起動するか、.deb をインストールしてください。

## 開発

1.3.5以降、デスクトップアプリはRust（[Tauri 2](https://tauri.app)）で実装されています。音声キャプチャ、デバイス上の音声認識、AIリクエスト、アカウント同期、ウィンドウ、アップデートを処理します。インターフェースは、システムのWebビューに描画される同じReactコードです。

```bash
cd app
npm install
npm run fetch:asr                               # speech engine for your platform
npx vite build --config vite.tauri.config.mts   # the interface
cd src-tauri
cargo run                                       # the app
```

| コマンド | 内容 |
|---|---|
| `cargo test --lib`（`app/src-tauri`内） | 自動回答テストを含むRustユニットテスト |
| `IGPT_SMOKE=1 MEETINGLY_USER_DATA=<temp folder> cargo run` | 一時プロファイルでアプリを起動し、ウィンドウ、文字起こし、AI、スクリーンショットを確認して終了 |
| `npx @tauri-apps/cli build` | このコンピューター用のインストーラーをビルド（全プラットフォーム向けのビルドはGitHub Actionsで実行） |
| `npm test` | インターフェースと共有コードのテスト |

```
app/src-tauri/  desktop app: Rust, Tauri 2, transcribe.cpp for on-device speech
app/src/        its interface: React 19, Vite 8, TypeScript, Tailwind
app/electron/   the previous Electron app (Linux 1.3.4, and the 1.3.5 update that moves Windows installs to Rust)
relay/          the small Node service behind the hosted plans (holds the API keys, picks the model per task)
docs/           images for this page
```

## FAQ

### Meetingly は無料ですか？

はい。無料プランでは、カード不要で1台のコンピューターから週50件のAI回答を利用できます。自分のAPIキーを使えば、Meetinglyによる制限は一切ありません。コードはApache-2.0のもとでオープンソース公開されています。

### Meetingly は Cluely の代替ですか？

はい。同じこと（通話中にオーバーレイでライブ回答）を行い、オープンソースで、Linux でも動作し、無料プランでも画面共有から非表示にでき、自分の API キーやローカルモデルで使えます。

### Zoom、Google Meet、Microsoft Teams で動作しますか？

はい、ほかの通話アプリでも使えます。Meetinglyはコンピューターの音声（Windowsではループバック、macOS 14.6以降ではオーディオタップ、LinuxではPulseAudioモニターデバイス）をキャプチャするため、会議に何かが参加することはなく、相手側にボットは表示されません。

### 画面共有から非表示になりますか？検出不能ですか？

Windows と macOS では、ウィンドウは OS の画面キャプチャ保護を使用するため、通常は画面共有や録画に含まれません。一部のキャプチャ方法では含まれる場合があり、Linux にはそのような保護はありません。また、Meetingly は監督ソフトウェアを回避する目的で作られていません。どんなツールも、正直に検出不能を約束することはできません。

### コーディング面接に役立ちますか？

はい。画面分析は押したときだけスクリーンショットを撮り、課題（LeetCode、HackerRank、CoderPad、Codility、または任意のエディタ）を読み取り、方針とコードで回答します。自分のキーを使う場合は、画像を受け付けるモデルを選んでください。

### AIなしで、文字起こしだけに使えますか？

はい。Listen を押すと、Meetingly がパソコン上の通話を28言語で時間制限なく文字起こしし、各セッションを *Documents/Meetingly* に .txt ファイルとして保存します。ライブ提案と自動回答は初期状態でオフになっており、自動で実行される唯一のAI処理は、ミーティング終了時のレポート作成です。

### 完全にオフラインで動作しますか？

音声認識はすでにコンピューター上で動作します。NVIDIA Nemotron（約560 MB）と、会議の言語で各文を書き直すモデル（550〜650 MB）をそれぞれ一度ダウンロードするだけです。回答先をローカルのOllamaモデルに指定すれば、コンピューターの外にデータが出ることはありません。

### どの言語に対応していますか？

文字起こしと回答の両方で 28 言語に対応しています: 英語、アラビア語、ブルガリア語、中国語、クロアチア語、チェコ語、デンマーク語、オランダ語、エストニア語、フィンランド語、フランス語、ドイツ語、ヒンディー語、ハンガリー語、イタリア語、日本語、韓国語、ノルウェー語、ポーランド語、ポルトガル語、ルーマニア語、ロシア語、スロバキア語、スペイン語、スウェーデン語、トルコ語、ウクライナ語、ベトナム語。

### データはどこに保存されますか？

文字起こしとレポートはあなたのコンピューターに保存されます。無料アカウントでは、Instructions、設定、会議レポートも他のコンピューターに同期されます。音声は保存されません。詳細: [プライバシーポリシー](https://meetinglyai.com/privacy)。

会議を当社のサーバーに保存しないようにするには、アプリの［設定］タブで *Keep meetings on this computer* をオンにしてください。文字起こしはお使いのコンピューター上で実行され、会議レポートは作成されず、会議がアカウントと同期されることもありません。AIに送信されるのは、使用した回答と提案された質問のみです。

## クレジット

デバイス上の音声認識は、[NVIDIA Nemotron 3.5 ASR Streaming](https://huggingface.co/handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf)（OpenMDW-1.1）と、Moondreamによる[Parakeet Ultra](https://huggingface.co/moondream/parakeet-ultra)（CC-BY-4.0）、Qwen teamおよびAlibabaによる[Qwen3-ASR](https://huggingface.co/Qwen/Qwen3-ASR-0.6B)（Apache-2.0）を使用し、[transcribe.cpp](https://github.com/handy-computer/transcribe.cpp)を通じて実行されます。

## コントリビュート

コントリビューションを歓迎します。[CONTRIBUTING](.github/CONTRIBUTING.md) を参照してください。セキュリティの問題: [SECURITY](.github/SECURITY.md)。

Meetingly が役に立ったら、⭐ で他の人が見つけやすくなります。

## スポンサー

Meetinglyの無料プランは、Claude、Codex、GPTモデル向けのAI APIゲートウェイである**[AI Prime Tech](https://aiprimetech.io)**上で動作します。1つのキーで安価にClaude APIとCodex APIへアクセスでき、プリペイドまたは時間制プランを選べ、Claude CodeとCodex CLIのセットアップガイドも用意されています。

<div align="center">
<sub>Apache-2.0 ライセンス。</sub>
</div>
