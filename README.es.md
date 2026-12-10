<p align="center"><b>Patrocinado por <a href="https://aiprimetech.io">AI Prime Tech</a></b>: una pasarela de API de AI con acceso barato a la API de Claude y la API de Codex. Una clave para modelos Claude Code, Codex CLI y GPT.</p>

<div align="center">

<img src="docs/logo.png" width="84" alt="Meetingly logo" />

# Meetingly: asistente de AI open-source para entrevistas y copiloto de reuniones

**La respuesta, mientras aún están preguntando.**

Meetingly es un asistente de IA gratuito y de código abierto para entrevistas de trabajo y reuniones en directo en Windows, macOS y Linux. Escucha Zoom, Google Meet, Microsoft Teams o cualquier otra llamada, la transcribe en tu propio ordenador y muestra la respuesta en pantalla en cuanto se hace una pregunta. Usa el plan gratuito (50 respuestas a la semana, sin tarjeta) o utiliza tu propia clave de OpenAI, OpenRouter u Ollama. Una alternativa gratuita a Cluely, Interview Coder, Final Round AI, LockedIn AI y Parakeet AI.

<p align="center"><!-- languages --><a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.ru.md">Русский</a> · <b>Español</b> · <a href="README.pt-BR.md">Português</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a></p>

<a href="https://meetinglyai.com/download/Meetingly-Setup.exe"><img src="https://img.shields.io/badge/Windows-1c1a17?style=for-the-badge&logo=windows&logoColor=white" alt="Download for Windows" /></a>
&nbsp;
<a href="https://meetinglyai.com/download/Meetingly-mac-arm64.dmg"><img src="https://img.shields.io/badge/macOS-1c1a17?style=for-the-badge&logo=apple&logoColor=white" alt="Download for macOS (Apple Silicon)" /></a>
&nbsp;
<a href="https://meetinglyai.com/download/Meetingly-linux.AppImage"><img src="https://img.shields.io/badge/Linux-1c1a17?style=for-the-badge&logo=linux&logoColor=white" alt="Download for Linux (AppImage)" /></a>

<sub>También: <a href="https://meetinglyai.com/download/Meetingly-mac-x64.dmg">Intel Mac</a> · <a href="https://meetinglyai.com/download/Meetingly-linux.deb">Debian / Ubuntu (.deb)</a> · <a href="https://meetinglyai.com/download/Meetingly.exe">Windows portable</a> · <a href="https://meetinglyai.com">meetinglyai.com</a></sub>

![License](https://img.shields.io/badge/license-Apache_2.0-blue)
![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-555)
![Speech recognition](https://img.shields.io/badge/speech_recognition-on--device-8a5cf6)
![Languages](https://img.shields.io/badge/languages-28-0a7ea4)
![Own key](https://img.shields.io/badge/own_API_key-OpenAI%20%7C%20OpenRouter%20%7C%20Ollama-2ea44f)

<img src="docs/demo.gif" width="880" alt="Meetingly answering interview questions as they are asked, with suggested questions on the left" />

</div>

## Guías prácticas

[Primeros pasos](https://meetinglyai.com/blog/ai-meeting-assistant-without-bot/) · [Flujos de datos locales y en la nube](https://meetinglyai.com/blog/local-vs-cloud-transcription/) · [Configuración de Ollama](https://meetinglyai.com/blog/meetingly-ollama-setup/) · [Plantilla de notas de reunión](https://meetinglyai.com/blog/meeting-notes-template/)

## Funciones

- **Respuestas reales, al instante.** Cuando la otra persona pregunte algo, pulsa *Answer* (o deja que la respuesta automática de Pro lo haga): una línea en negrita que puedas decir y, después, algunos puntos clave para ampliar. Sin consejos ni «podrías mencionar…».
- **Preguntas sugeridas.** Una columna lateral sigue la conversación y ofrece preguntas con un clic: la pregunta que te acaban de hacer, términos que surgieron, la probable siguiente pregunta.
- **Reconocimiento de voz en tu ordenador.** NVIDIA Nemotron transcribe localmente en 28 idiomas mientras las personas hablan. Cuando termina una frase, un segundo modelo vuelve a escribirla con mayor precisión: Parakeet Ultra para 20 idiomas europeos y Qwen3-ASR para chino, japonés, coreano y vietnamita. La transcripción opcional en la nube envía el audio a Deepgram.
- **Tú y ellos, separados.** Tu micrófono y el audio de la llamada se transcriben por separado, así que la transcripción se lee como un chat.
- **Análisis de pantalla.** Un clic lee lo que hay en tu pantalla (una tarea de programación, una diapositiva, una pregunta) y lo responde.
- **Protección del contenido al compartir pantalla.** Usa la protección del sistema operativo en Windows y macOS. Algunos métodos de captura aún pueden incluir la ventana; Linux no ofrece la misma protección.
- **Informes de reunión.** Cada reunión termina con un resumen, decisiones, tareas y seguimientos.
- **Transcripciones guardadas como archivos de texto.** Cada sesión se guarda en *Documents/Meetingly* como un archivo .txt sencillo, con Tú y Ellos en cada turno, así que Meetingly también funciona como una aplicación gratuita de transcripción, sin AI ni cuenta.
- **Tu propia clave de API, o ninguna nuestra.** Usa el plan gratis, o apunta Meetingly a OpenAI, OpenRouter, un modelo local de Ollama o cualquier endpoint compatible con OpenAI.
- **Se actualiza solo** en Windows, macOS y Linux, nunca en medio de una llamada.

**Funciona con** Zoom, Google Meet, Microsoft Teams, reuniones de Slack, Discord, Webex y cualquier otra app que reproduzca la llamada en tu ordenador. Ningún bot se une a la reunión: Meetingly escucha el audio de tu ordenador.

## Para qué lo usa la gente

- **Entrevistas de trabajo.** Responde preguntas conductuales, técnicas y de RR. HH. a partir de tu CV y la descripción del puesto, que pegas una vez en *Instructions*.
- **Entrevistas de programación.** El análisis de pantalla lee la tarea en pantalla (LeetCode, HackerRank, CoderPad, Codility o un editor compartido) y responde con un enfoque y código.
- **Ventas y llamadas con clientes.** La respuesta a la pregunta de un cliente mientras aún está hablando, y después un informe con los siguientes pasos.
- **Reuniones y clases.** Una transcripción en directo en 28 idiomas, preguntas sugeridas y un resumen con decisiones y tareas.

## Dos formas de usarlo

**Cuenta gratuita.** Haz clic en *Regístrate gratis* en el panel: 50 respuestas de IA a la semana, sin tarjeta. Las Instructions (tu CV, la descripción del puesto), los ajustes y los informes de reuniones están en tu [panel web](https://account.meetinglyai.com) y se sincronizan con todos tus ordenadores.

| | Gratis | Lite | Pro |
|---|---|---|---|
| Precio | $0 | $9.99 / mes | $19.99 / mes |
| Respuestas | 50 a la semana | 150 al día | 300 al día |
| Respuesta automática (responde las preguntas a medida que se hacen) | — (pulsa Responder) | Incluida | Incluida |
| Análisis de pantalla | 3 al día | 15 al día | 50 al día |
| Sugerencias en directo | Unos 30 minutos al día | Unas 2 horas al día | Unas 4 horas al día |
| Informes de reuniones | 1 al día | 5 al día | 20 al día |
| Ordenadores | 1 | 1 | 2 |

Paga con tarjeta, o con SBP o cripto, en la [página de planes](https://account.meetinglyai.com/dashboard/plan). Publica sobre Meetingly y consigue Pro gratis: consulta la [recompensa para creadores](https://meetinglyai.com/creators/).

**Tu propia clave, sin cuenta.** Abre el menú de Meetingly (el icono de la bandeja junto al reloj) y elige *Use your own API key…*, selecciona un proveedor, pega una clave y elige un modelo. Las respuestas van directamente de tu ordenador a ese proveedor; nada pasa por los servidores de Meetingly, y no hay más límites que los de tu proveedor.

| Proveedor | Dirección de API | Clave |
|---|---|---|
| OpenAI | `https://api.openai.com/v1` | de platform.openai.com |
| OpenRouter | `https://openrouter.ai/api/v1` | de openrouter.ai |
| AI/ML API | `https://api.aimlapi.com/v1` | de aimlapi.com |
| Ollama (totalmente local) | `http://localhost:11434/v1` | ninguna |
| Cualquier cosa compatible con OpenAI (LM Studio, vLLM, LiteLLM…) | su dirección `/v1` | si necesita una |

La versión 1.2.3 requiere un llavero seguro del sistema operativo antes de guardar una clave de API. Las claves existentes en texto plano se migran cuando hay almacenamiento seguro disponible; un llavero no disponible no borra la configuración guardada. El análisis de pantalla necesita un modelo que acepte imágenes.

## Meetingly frente a Cluely, Pluely, Interview Coder, Final Round AI, LockedIn AI y Parakeet AI

| | **Meetingly** | Cluely | Pluely | Interview Coder | Final Round AI | LockedIn AI | Parakeet AI |
|---|---|---|---|---|---|---|---|
| Precio | **Gratis**, Lite $9.99, Pro $19.99 / mes | Plan gratuito, Pro $19.99 / mes | Gratis con tus propias claves, Pro desde $15 / mes, $120 de por vida | $299 / mes o $799 de por vida | Pro desde $25 / mes | $54.99 / mes, o $39.99 / mes facturados cada 3 meses | €129.90 / mes, o créditos |
| Respuestas gratuitas de IA sin clave propia | **50 a la semana** | "Respuestas de IA limitadas" | — | Ninguna: la IA requiere una suscripción | Ninguna: las sesiones en directo requieren Pro | — | Una sesión de 10 minutos |
| Oculto al compartir pantalla | **Todos los planes; se aplican limitaciones del sistema operativo y del método de captura** | Solo Pro + Undetectability, $149.99 / mes | Todos los planes | Todos los planes | Pro | — | Planes de pago |
| Linux | **AppImage y .deb** | — | .deb | — | — | — | Solo en Chrome |
| Open source | **Apache-2.0** | — | GPL-3.0 | — | — | — | — |
| Usa tu propia clave de API | **OpenAI, OpenRouter, Ollama…** | — | Sí | — | — | — | — |
| Reconocimiento de voz en tu ordenador | **Sí, 28 idiomas** | — | — | — | — | — | — |

<sub>De la web de cada producto (<a href="https://cluely.com/pricing">cluely.com/pricing</a>, <a href="https://pluely.com/pricing">pluely.com/pricing</a>, <a href="https://www.interviewcoder.co">interviewcoder.co</a>, <a href="https://www.finalroundai.com/pricing">finalroundai.com/pricing</a>, <a href="https://www.lockedinai.com/pricing">lockedinai.com/pricing</a>, <a href="https://www.parakeet-ai.com/pricing">parakeet-ai.com/pricing</a>), 5–11 de octubre de 2026. — significa que no se menciona allí.</sub>

<div align="center">
<img src="docs/transcript.jpg" width="720" alt="Live transcript with You and Them separated, and suggested questions" />
</div>

## Cómo funciona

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

El audio se procesa en tu ordenador cuando se selecciona la transcripción local. Al elegir la transcripción en la nube, el audio se envía a Deepgram a través del relé. Las respuestas de la IA utilizan el texto pertinente de la transcripción, las preguntas y las capturas de pantalla solicitadas: mediante el relé/proveedor alojado o directamente a través de tu propio endpoint. La sincronización de cuentas conectadas utiliza una ruta de datos independiente.

## Notas de instalación

Los instaladores aún no están firmados con código, así que el primer inicio lo pedirá una vez:

- **Windows:** SmartScreen dice que la app no se reconoce. Haz clic en *Más información* y luego en *Ejecutar de todos modos*.
- **macOS:** abre Ajustes del Sistema → Privacidad y seguridad y haz clic en *Abrir de todos modos*. Mantén la app en Aplicaciones para que pueda actualizarse sola.
- **Linux:** `chmod +x Meetingly-linux.AppImage` y ejecútalo, o instala el .deb.

## Desarrollo

Desde la versión 1.3.5, la aplicación de escritorio está escrita en Rust ([Tauri 2](https://tauri.app)): captura de audio, reconocimiento de voz en el dispositivo, solicitudes de IA, sincronización de cuentas, ventanas y actualizaciones. La interfaz usa el mismo código React, renderizado en la vista web del sistema.

```bash
cd app
npm install
npm run fetch:asr                               # speech engine for your platform
npx vite build --config vite.tauri.config.mts   # the interface
cd src-tauri
cargo run                                       # the app
```

| Comando | Qué hace |
|---|---|
| `cargo test --lib` (en `app/src-tauri`) | Pruebas unitarias de Rust, incluidas las pruebas de respuesta automática |
| `IGPT_SMOKE=1 MEETINGLY_USER_DATA=<temp folder> cargo run` | Inicia la aplicación con un perfil temporal, comprueba las ventanas, la transcripción, la IA y las capturas de pantalla, y ciérrala |
| `npx @tauri-apps/cli build` | Compila el instalador para este equipo (todas las plataformas se compilan en GitHub Actions) |
| `npm test` | Pruebas de la interfaz y del código compartido |

```
app/src-tauri/  desktop app: Rust, Tauri 2, transcribe.cpp for on-device speech
app/src/        its interface: React 19, Vite 8, TypeScript, Tailwind
app/electron/   the previous Electron app (Linux 1.3.4, and the 1.3.5 update that moves Windows installs to Rust)
relay/          the small Node service behind the hosted plans (holds the API keys, picks the model per task)
docs/           images for this page
```

## FAQ

### ¿Meetingly es gratis?

Sí. El plan gratuito ofrece 50 respuestas de IA a la semana, sin tarjeta, en un ordenador. Con tu propia clave de API, Meetingly no impone ningún límite. El código es de código abierto bajo Apache-2.0.

### ¿Meetingly es una alternativa a Cluely?

Sí. Hace el mismo trabajo (respuestas en directo en una superposición durante una llamada), y es open source, también funciona en Linux, se oculta al compartir pantalla en el plan gratis y funciona con tu propia clave de API o un modelo local.

### ¿Funciona con Zoom, Google Meet y Microsoft Teams?

Sí, y con cualquier otra aplicación de llamadas. Meetingly captura el audio de tu equipo (loopback en Windows, una captura de audio en macOS 14.6 y versiones posteriores, dispositivos de monitorización PulseAudio en Linux), por lo que nada se une a la reunión y la otra parte no ve ningún bot.

### ¿Se oculta al compartir pantalla? ¿Es indetectable?

En Windows y macOS, las ventanas usan la protección de captura de pantalla del sistema operativo, por lo que las pantallas compartidas y las grabaciones normalmente las excluyen. Algunos métodos de captura aún pueden incluirlas, Linux no tiene esa protección y Meetingly no está creado para eludir software de supervisión. Ninguna herramienta puede prometer honestamente ser indetectable.

### ¿Puede ayudar en entrevistas de programación?

Sí. El análisis de pantalla toma una captura solo cuando lo pulsas, lee la tarea (LeetCode, HackerRank, CoderPad, Codility o cualquier editor) y responde con un enfoque y código. Con tu propia clave, elige un modelo que acepte imágenes.

### ¿Puedo usarlo solo para transcribir, sin AI?

Sí. Pulsa Listen y Meetingly transcribe la llamada en tu ordenador en 28 idiomas, sin límite de tiempo, y guarda cada sesión como un archivo .txt en *Documents/Meetingly*. Las sugerencias en directo y el auto-answer están desactivados al principio; el único paso de AI que se ejecuta por sí solo es el informe al final de una reunión.

### ¿Puede funcionar totalmente sin conexión?

El reconocimiento de voz ya se ejecuta en tu ordenador: NVIDIA Nemotron (unos 560 MB) y el modelo que reescribe cada frase en el idioma de tu reunión (entre 550 y 650 MB), descargados una sola vez. Dirige las respuestas a un modelo local de Ollama y nada saldrá de tu ordenador.

### ¿Qué idiomas admite?

28, tanto para transcripción como para respuestas: inglés, árabe, búlgaro, chino, croata, checo, danés, neerlandés, estonio, finés, francés, alemán, hindi, húngaro, italiano, japonés, coreano, noruego, polaco, portugués, rumano, ruso, eslovaco, español, sueco, turco, ucraniano y vietnamita.

### ¿Dónde se almacenan mis datos?

Las transcripciones y los informes se guardan en tu ordenador. Con una cuenta gratuita, tus Instructions, ajustes e informes de reuniones también se sincronizan con tus otros ordenadores. El audio no se almacena. Detalles: [política de privacidad](https://meetinglyai.com/privacy).

Para mantener las reuniones fuera de nuestros servidores, activa *Keep meetings on this computer* en la pestaña Settings de la aplicación: la transcripción se ejecuta en tu ordenador, no se genera ningún informe de la reunión y las reuniones no se sincronizan con tu cuenta. Solo se envían a la AI las respuestas y preguntas sugeridas que utilices.

## Créditos

El reconocimiento de voz en el dispositivo funciona mediante [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) con [NVIDIA Nemotron 3.5 ASR Streaming](https://huggingface.co/handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf) (OpenMDW-1.1), [Parakeet Ultra](https://huggingface.co/moondream/parakeet-ultra) de Moondream (CC-BY-4.0) y [Qwen3-ASR](https://huggingface.co/Qwen/Qwen3-ASR-0.6B) del equipo de Qwen, Alibaba (Apache-2.0).

## Contribuir

Las contribuciones son bienvenidas; consulta [CONTRIBUTING](.github/CONTRIBUTING.md). Problemas de seguridad: [SECURITY](.github/SECURITY.md).

Si Meetingly te ayuda, una ⭐ ayuda a que otras personas lo encuentren.

## Patrocinador

El plan gratuito de Meetingly funciona con **[AI Prime Tech](https://aiprimetech.io)**, una pasarela de API de AI para modelos Claude, Codex y GPT: acceso barato a Claude API y Codex API con una sola clave, prepago o con un plan por tiempo, con guías de configuración para Claude Code y Codex CLI.

<div align="center">
<sub>Licencia Apache-2.0.</sub>
</div>
