<p align="center"><b>При поддержке <a href="https://aiprimetech.io">AI Prime Tech</a></b>: AI API-шлюз с недорогим доступом к Claude API и Codex API. Один ключ для Claude Code, Codex CLI и моделей GPT.</p>

<div align="center">

<img src="docs/logo.png" width="84" alt="Meetingly logo" />

# Meetingly: open-source AI-ассистент для собеседований и помощник на встречах

**Ответ — пока вопрос ещё задают.**

Meetingly — бесплатный AI-ассистент с открытым исходным кодом для собеседований и онлайн-встреч на Windows, macOS и Linux. Он слушает Zoom, Google Meet, Microsoft Teams или любой другой звонок, расшифровывает речь на вашем компьютере и выводит ответ на экран сразу после вопроса. Используйте бесплатный тариф (50 ответов в неделю, без карты) или подключите собственный ключ OpenAI, OpenRouter или Ollama. Бесплатная альтернатива Cluely, Interview Coder, Final Round AI, LockedIn AI и Parakeet AI.

<p align="center"><!-- languages --><a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <b>Русский</b> · <a href="README.es.md">Español</a> · <a href="README.pt-BR.md">Português</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a></p>

<a href="https://meetinglyai.com/download/Meetingly-Setup.exe"><img src="https://img.shields.io/badge/Windows-1c1a17?style=for-the-badge&logo=windows&logoColor=white" alt="Download for Windows" /></a>
&nbsp;
<a href="https://meetinglyai.com/download/Meetingly-mac-arm64.dmg"><img src="https://img.shields.io/badge/macOS-1c1a17?style=for-the-badge&logo=apple&logoColor=white" alt="Download for macOS (Apple Silicon)" /></a>
&nbsp;
<a href="https://meetinglyai.com/download/Meetingly-linux.AppImage"><img src="https://img.shields.io/badge/Linux-1c1a17?style=for-the-badge&logo=linux&logoColor=white" alt="Download for Linux (AppImage)" /></a>

<sub>Также: <a href="https://meetinglyai.com/download/Meetingly-mac-x64.dmg">Intel Mac</a> · <a href="https://meetinglyai.com/download/Meetingly-linux.deb">Debian / Ubuntu (.deb)</a> · <a href="https://meetinglyai.com/download/Meetingly.exe">Windows portable</a> · <a href="https://meetinglyai.com">meetinglyai.com</a></sub>

![License](https://img.shields.io/badge/license-Apache_2.0-blue)
![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-555)
![Speech recognition](https://img.shields.io/badge/speech_recognition-on--device-8a5cf6)
![Languages](https://img.shields.io/badge/languages-28-0a7ea4)
![Own key](https://img.shields.io/badge/own_API_key-OpenAI%20%7C%20OpenRouter%20%7C%20Ollama-2ea44f)

<img src="docs/demo.gif" width="880" alt="Meetingly answering interview questions as they are asked, with suggested questions on the left" />

</div>

## Практические руководства

[Начало работы](https://meetinglyai.com/blog/ai-meeting-assistant-without-bot/) · [Локальные и облачные потоки данных](https://meetinglyai.com/blog/local-vs-cloud-transcription/) · [Настройка Ollama](https://meetinglyai.com/blog/meetingly-ollama-setup/) · [Шаблон заметок встречи](https://meetinglyai.com/blog/meeting-notes-template/)

## Возможности

- **Настоящие ответы — мгновенно.** Когда собеседник что-то спрашивает, нажмите *Answer* (или позвольте автоответчику Pro сделать это): одна жирная фраза, которую можно произнести, а затем несколько ключевых пунктов для развития ответа. Никаких советов и «можно упомянуть…».
- **Подсказки с вопросами.** Боковая колонка следит за разговором и предлагает вопросы в один клик: только что заданный вопрос, всплывшие термины, вероятный следующий вопрос.
- **Распознавание речи на вашем компьютере.** NVIDIA Nemotron локально расшифровывает речь на 28 языках. Когда предложение заканчивается, вторая модель повторно расшифровывает его точнее: Parakeet Ultra — для 20 европейских языков, Qwen3-ASR — для китайского, японского, корейского и вьетнамского. При выборе облачной расшифровки аудио вместо этого отправляется в Deepgram.
- **Вы и собеседники — отдельно.** Ваш микрофон и звук звонка расшифровываются раздельно, поэтому расшифровка читается как чат.
- **Анализ экрана.** Один клик считывает то, что на экране (задачу по коду, слайд, вопрос), и отвечает.
- **Защита контента при демонстрации экрана.** Использует защиту ОС на Windows и macOS. Некоторые способы захвата всё равно могут включить окно; Linux не предлагает такой же защиты.
- **Отчёты по встречам.** Каждая встреча заканчивается кратким итогом, решениями, задачами и последующими шагами.
- **Транскрипты сохраняются как текстовые файлы.** Каждый сеанс сохраняется в *Documents/Meetingly* как обычный файл .txt с репликами You и Them, поэтому Meetingly также работает как бесплатное приложение для транскрибации — без AI и аккаунта.
- **Свой API-ключ — или ни одного нашего.** Используйте бесплатный план или подключите Meetingly к OpenAI, OpenRouter, локальной модели Ollama или любому OpenAI-совместимому endpoint.
- **Обновляется сам** на Windows, macOS и Linux — никогда во время звонка.

**Работает с** Zoom, Google Meet, Microsoft Teams, Slack huddles, Discord, Webex и любым другим приложением, которое воспроизводит звонок на вашем компьютере. Бот не подключается к встрече: Meetingly слушает аудио вашего компьютера.

## Для чего его используют

- **Собеседования.** Ответы на поведенческие, технические и HR-вопросы на основе вашего CV и описания вакансии, которые вы один раз вставляете в *Instructions*.
- **Технические собеседования с кодом.** Анализ экрана считывает задачу на экране (LeetCode, HackerRank, CoderPad, Codility или общий редактор) и отвечает подходом и кодом.
- **Продажи и звонки с клиентами.** Ответ на вопрос клиента, пока он ещё говорит, и отчёт со следующими шагами после звонка.
- **Встречи и лекции.** Живая расшифровка на 28 языках, предлагаемые вопросы и резюме с решениями и задачами.

## Два способа использовать

**Бесплатный аккаунт.** Нажмите *Sign up free* на панели: 50 AI-ответов в неделю, карта не нужна. Instructions (ваше резюме, описание вакансии), настройки и отчёты о встречах хранятся в [веб-панели](https://account.meetinglyai.com) и синхронизируются на всех компьютерах.

| | Бесплатно | Lite | Pro |
|---|---|---|---|
| Цена | $0 | $9.99 / месяц | $19.99 / месяц |
| Ответы | 50 в неделю | 150 в день | 300 в день |
| Автоответ (отвечает на вопросы по мере их поступления) | — (нажмите «Ответить») | Включено | Включено |
| Анализ экрана | 3 в день | 15 в день | 50 в день |
| Подсказки в реальном времени | Около 30 минут в день | Около 2 часов в день | Около 4 часов в день |
| Отчёты о встречах | 1 в день | 5 в день | 20 в день |
| Компьютеры | 1 | 1 | 2 |

Оплатите картой, через SBP или криптовалютой на [странице плана](https://account.meetinglyai.com/dashboard/plan). Расскажите о Meetingly и получите Pro бесплатно: см. [creator reward](https://meetinglyai.com/creators/).

**Свой ключ, без аккаунта.** Откройте меню Meetingly (значок в трее рядом с часами) и выберите *Use your own API key…*, выберите провайдера, вставьте ключ и выберите модель. Ответы идут напрямую с вашего компьютера к этому провайдеру; через серверы Meetingly ничего не проходит, а лимиты — только у вашего провайдера.

| Провайдер | API-адрес | Ключ |
|---|---|---|
| OpenAI | `https://api.openai.com/v1` | с platform.openai.com |
| OpenRouter | `https://openrouter.ai/api/v1` | с openrouter.ai |
| AI/ML API | `https://api.aimlapi.com/v1` | с aimlapi.com |
| Ollama (полностью локально) | `http://localhost:11434/v1` | нет |
| Любой OpenAI-совместимый вариант (LM Studio, vLLM, LiteLLM…) | его адрес `/v1` | если нужен |

Версия 1.2.3 требует защищённое хранилище ключей ОС перед сохранением API-ключа. Существующие ключи в открытом виде переносятся, когда доступно защищённое хранилище; недоступное хранилище ключей не удаляет сохранённую настройку. Для анализа экрана нужна модель, принимающая изображения.

## Meetingly vs Cluely, Pluely, Interview Coder, Final Round AI, LockedIn AI и Parakeet AI

| | **Meetingly** | Cluely | Pluely | Interview Coder | Final Round AI | LockedIn AI | Parakeet AI |
|---|---|---|---|---|---|---|---|
| Цена | **Бесплатно**, Lite $9.99, Pro $19.99 / месяц | Бесплатный тариф, Pro $19.99 / месяц | Бесплатно со своими ключами, Pro от $15 / месяц, $120 навсегда | $299 / месяц или $799 навсегда | Pro от $25 / месяц | $54.99 / месяц или $39.99 / месяц при оплате каждые 3 месяца | €129.90 / месяц или кредиты |
| Бесплатные AI-ответы без собственного ключа | **50 в неделю** | "Ограниченные AI-ответы" | — | Нет: для AI нужна подписка | Нет: для онлайн-сессий нужен Pro | — | Одна 10-минутная сессия |
| Скрытие при демонстрации экрана | **На каждом плане; действуют ограничения ОС и способа захвата** | Только Pro + Undetectability, $149.99 / месяц | На каждом плане | На каждом плане | Pro | — | Платные планы |
| Linux | **AppImage и .deb** | — | .deb | — | — | — | Только в Chrome |
| Open source | **Apache-2.0** | — | GPL-3.0 | — | — | — | — |
| Использование собственного API-ключа | **OpenAI, OpenRouter, Ollama…** | — | Да | — | — | — | — |
| Распознавание речи на вашем компьютере | **Да, 28 языков** | — | — | — | — | — | — |

<sub>С собственных сайтов продуктов (<a href="https://cluely.com/pricing">cluely.com/pricing</a>, <a href="https://pluely.com/pricing">pluely.com/pricing</a>, <a href="https://www.interviewcoder.co">interviewcoder.co</a>, <a href="https://www.finalroundai.com/pricing">finalroundai.com/pricing</a>, <a href="https://www.lockedinai.com/pricing">lockedinai.com/pricing</a>, <a href="https://www.parakeet-ai.com/pricing">parakeet-ai.com/pricing</a>), 5–11 октября 2026. — означает, что там не упомянуто.</sub>

<div align="center">
<img src="docs/transcript.jpg" width="720" alt="Live transcript with You and Them separated, and suggested questions" />
</div>

## Как это работает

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

При выборе локальной расшифровки аудио обрабатывается на вашем компьютере. При выборе облачной расшифровки аудио отправляется через ретранслятор в Deepgram. Для ответов AI используются соответствующий текст расшифровки, вопросы и запрошенные снимки экрана: через размещённый в облаке ретранслятор или провайдера либо напрямую через вашу конечную точку. Синхронизация подключённой учётной записи выполняется по отдельному каналу передачи данных.

## Примечания по установке

Установщики пока не подписаны кодовой подписью, поэтому при первом запуске появится один запрос:

- **Windows:** SmartScreen сообщит, что приложение не распознано. Нажмите *More info*, затем *Run anyway*.
- **macOS:** откройте System Settings → Privacy & Security и нажмите *Open Anyway*. Держите приложение в Applications, чтобы оно могло обновляться самостоятельно.
- **Linux:** выполните `chmod +x Meetingly-linux.AppImage` и запустите его или установите .deb.

## Разработка

Начиная с версии 1.3.5 десктопное приложение написано на Rust ([Tauri 2](https://tauri.app)): захват аудио, распознавание речи на устройстве, AI-запросы, синхронизация аккаунта, окна и обновления. Интерфейс использует тот же код React, отображаемый в системном веб-представлении.

```bash
cd app
npm install
npm run fetch:asr                               # speech engine for your platform
npx vite build --config vite.tauri.config.mts   # the interface
cd src-tauri
cargo run                                       # the app
```

| Команда | Что делает |
|---|---|
| `cargo test --lib` (в `app/src-tauri`) | Модульные тесты Rust, включая тесты автоответов |
| `IGPT_SMOKE=1 MEETINGLY_USER_DATA=<temp folder> cargo run` | Запустить приложение с временным профилем, проверить окна, транскрипцию, AI и снимки экрана, затем выйти |
| `npx @tauri-apps/cli build` | Собрать установщик для этого компьютера (сборки для всех платформ выполняются в GitHub Actions) |
| `npm test` | Тесты интерфейса и общего кода |

```
app/src-tauri/  desktop app: Rust, Tauri 2, transcribe.cpp for on-device speech
app/src/        its interface: React 19, Vite 8, TypeScript, Tailwind
app/electron/   the previous Electron app (Linux 1.3.4, and the 1.3.5 update that moves Windows installs to Rust)
relay/          the small Node service behind the hosted plans (holds the API keys, picks the model per task)
docs/           images for this page
```

## FAQ

### Meetingly бесплатный?

Да. Бесплатный тариф включает 50 AI-ответов в неделю без карты на одном компьютере. С собственным API-ключом ограничений Meetingly нет. Исходный код открыт по лицензии Apache-2.0.

### Meetingly — альтернатива Cluely?

Да. Он делает то же самое (живые ответы в оверлее во время звонка), при этом он open source, также работает на Linux, скрывается при демонстрации экрана на бесплатном плане и работает с вашим API-ключом или локальной моделью.

### Он работает с Zoom, Google Meet и Microsoft Teams?

Да, как и с любым другим приложением для звонков. Meetingly захватывает звук компьютера (loopback на Windows, перехват аудио на macOS 14.6 и новее, устройства мониторинга PulseAudio на Linux), поэтому к встрече ничего не подключается и собеседники не видят бота.

### Он скрыт при демонстрации экрана? Его невозможно обнаружить?

На Windows и macOS окна используют защиту ОС от захвата экрана, поэтому при демонстрации экрана и в записях они обычно не видны. Некоторые способы захвата всё равно могут их включить, в Linux такой защиты нет, а Meetingly не создан для обхода прокторингового ПО. Ни один инструмент не может честно обещать, что его невозможно обнаружить.

### Может ли он помочь на coding interviews?

Да. Анализ экрана делает скриншот только по вашему нажатию, считывает задачу (LeetCode, HackerRank, CoderPad, Codility или любой редактор) и отвечает подходом и кодом. При использовании собственного ключа выберите модель, которая принимает изображения.

### Можно ли использовать его только для транскрибации, без AI?

Да. Нажмите Listen, и Meetingly транскрибирует звонок на вашем компьютере на 28 языках без ограничения по времени, сохраняя каждый сеанс как файл .txt в *Documents/Meetingly*. Живые подсказки и автоответ отключены; единственный автоматически выполняемый этап с AI — отчёт в конце встречи.

### Может ли он работать полностью офлайн?

Распознавание речи уже работает на вашем компьютере: NVIDIA Nemotron (около 560 МБ) и модель, которая переписывает каждое предложение на языке вашей встречи (550–650 МБ); каждая из них загружается один раз. Направьте ответы в локальную модель Ollama — и данные не покинут ваш компьютер.

### Какие языки он поддерживает?

28, как для расшифровки, так и для ответов: английский, арабский, болгарский, китайский, хорватский, чешский, датский, нидерландский, эстонский, финский, французский, немецкий, хинди, венгерский, итальянский, японский, корейский, норвежский, польский, португальский, румынский, русский, словацкий, испанский, шведский, турецкий, украинский и вьетнамский.

### Где хранятся мои данные?

Расшифровки и отчёты сохраняются на вашем компьютере. В бесплатном аккаунте ваши инструкции, настройки и отчёты о встречах также синхронизируются с другими вашими компьютерами. Аудио не хранится. Подробности: [политика конфиденциальности](https://meetinglyai.com/privacy).

Чтобы встречи не попадали на наши серверы, включите *Хранить встречи на этом компьютере* на вкладке настроек приложения: транскрибация выполняется на вашем компьютере, отчёт о встрече не создаётся, а встречи не синхронизируются с вашей учётной записью. В ИИ отправляются только используемые вами ответы и предложенные вопросы.

## Благодарности

Распознавание речи на устройстве работает через [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) с использованием [NVIDIA Nemotron 3.5 ASR Streaming](https://huggingface.co/handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf) (OpenMDW-1.1), [Parakeet Ultra](https://huggingface.co/moondream/parakeet-ultra) от Moondream (CC-BY-4.0) и [Qwen3-ASR](https://huggingface.co/Qwen/Qwen3-ASR-0.6B) от команды Qwen, Alibaba (Apache-2.0).

## Участие в разработке

Вклады приветствуются, см. [CONTRIBUTING](.github/CONTRIBUTING.md). Вопросы безопасности: [SECURITY](.github/SECURITY.md).

Если Meetingly вам помогает, ⭐ поможет другим людям найти его.

## Спонсор

Бесплатный план Meetingly работает на **[AI Prime Tech](https://aiprimetech.io)** — AI API-шлюзе для моделей Claude, Codex и GPT: недорогой доступ к Claude API и Codex API по одному ключу, с предоплатой или тарифом по времени, с руководствами по настройке Claude Code и Codex CLI.

<div align="center">
<sub>Лицензия Apache-2.0.</sub>
</div>
