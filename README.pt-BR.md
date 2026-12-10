<p align="center"><b>Patrocinado por <a href="https://aiprimetech.io">AI Prime Tech</a></b>: um gateway de API de IA com acesso barato às APIs Claude e Codex. Uma chave para Claude Code, Codex CLI e modelos GPT.</p>

<div align="center">

<img src="docs/logo.png" width="84" alt="Meetingly logo" />

# Meetingly: assistente de IA open-source para entrevistas e copiloto de reuniões

**A resposta, enquanto ainda estão perguntando.**

Meetingly é um assistente de IA gratuito e de código aberto para entrevistas de emprego e reuniões ao vivo no Windows, macOS e Linux. Ele ouve o Zoom, Google Meet, Microsoft Teams ou qualquer outra chamada, faz a transcrição no seu próprio computador e exibe a resposta na tela assim que uma pergunta é feita. Use o plano gratuito (50 respostas por semana, sem cartão) ou utilize sua própria chave da OpenAI, OpenRouter ou Ollama. Uma alternativa gratuita ao Cluely, Interview Coder, Final Round AI, LockedIn AI e Parakeet AI.

<p align="center"><!-- languages --><a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.ru.md">Русский</a> · <a href="README.es.md">Español</a> · <b>Português</b> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a></p>

<a href="https://meetinglyai.com/download/Meetingly-Setup.exe"><img src="https://img.shields.io/badge/Windows-1c1a17?style=for-the-badge&logo=windows&logoColor=white" alt="Download for Windows" /></a>
&nbsp;
<a href="https://meetinglyai.com/download/Meetingly-mac-arm64.dmg"><img src="https://img.shields.io/badge/macOS-1c1a17?style=for-the-badge&logo=apple&logoColor=white" alt="Download for macOS (Apple Silicon)" /></a>
&nbsp;
<a href="https://meetinglyai.com/download/Meetingly-linux.AppImage"><img src="https://img.shields.io/badge/Linux-1c1a17?style=for-the-badge&logo=linux&logoColor=white" alt="Download for Linux (AppImage)" /></a>

<sub>Também: <a href="https://meetinglyai.com/download/Meetingly-mac-x64.dmg">Intel Mac</a> · <a href="https://meetinglyai.com/download/Meetingly-linux.deb">Debian / Ubuntu (.deb)</a> · <a href="https://meetinglyai.com/download/Meetingly.exe">Windows portátil</a> · <a href="https://meetinglyai.com">meetinglyai.com</a></sub>

![License](https://img.shields.io/badge/license-Apache_2.0-blue)
![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-555)
![Speech recognition](https://img.shields.io/badge/speech_recognition-on--device-8a5cf6)
![Languages](https://img.shields.io/badge/languages-28-0a7ea4)
![Own key](https://img.shields.io/badge/own_API_key-OpenAI%20%7C%20OpenRouter%20%7C%20Ollama-2ea44f)

<img src="docs/demo.gif" width="880" alt="Meetingly answering interview questions as they are asked, with suggested questions on the left" />

</div>

## Guias práticos

[Comece aqui](https://meetinglyai.com/blog/ai-meeting-assistant-without-bot/) · [Fluxos de dados locais e na nuvem](https://meetinglyai.com/blog/local-vs-cloud-transcription/) · [Configuração do Ollama](https://meetinglyai.com/blog/meetingly-ollama-setup/) · [Modelo de notas de reunião](https://meetinglyai.com/blog/meeting-notes-template/)

## Recursos

- **Respostas reais, na hora.** Quando a outra pessoa perguntar algo, pressione *Responder* (ou deixe o recurso de resposta automática do Pro fazer isso): uma frase em negrito que você pode dizer, seguida de alguns pontos-chave para desenvolver. Sem coaching, sem “você poderia mencionar…”.
- **Perguntas sugeridas.** Uma coluna lateral acompanha a conversa e oferece perguntas com um clique: a pergunta que acabaram de fazer, termos que surgiram, a provável próxima pergunta.
- **Reconhecimento de fala no seu computador.** NVIDIA Nemotron transcreve localmente em 28 idiomas enquanto as pessoas falam. Quando uma frase termina, um segundo modelo a transcreve novamente com mais precisão: Parakeet Ultra para 20 idiomas europeus, Qwen3-ASR para chinês, japonês, coreano e vietnamita. Como opção, a transcrição na nuvem envia o áudio para o Deepgram.
- **Você e Eles, separados.** Seu microfone e o áudio da chamada são transcritos separadamente, então a transcrição parece um chat.
- **Análise de tela.** Um clique lê o que está na sua tela (uma tarefa de código, um slide, uma pergunta) e responde.
- **Proteção de conteúdo no compartilhamento de tela.** Usa a proteção do sistema operacional no Windows e macOS. Alguns métodos de captura ainda podem incluir a janela; Linux não oferece a mesma proteção.
- **Relatórios de reunião.** Toda reunião termina com um resumo, decisões, itens de ação e acompanhamentos.
- **Transcrições salvas como arquivos de texto.** Cada sessão é salva em *Documents/Meetingly* como um arquivo .txt simples, com You e Them em cada turno. Assim, o Meetingly também funciona como um app gratuito de transcrição, sem AI e sem conta.
- **Sua própria chave de API, ou nenhuma nossa.** Use o plano grátis, ou aponte o Meetingly para OpenAI, OpenRouter, um modelo Ollama local ou qualquer endpoint compatível com OpenAI.
- **Atualiza sozinho** no Windows, macOS e Linux, nunca no meio de uma chamada.

**Funciona com** Zoom, Google Meet, Microsoft Teams, huddles do Slack, Discord, Webex e qualquer outro app que reproduza a chamada no seu computador. Nenhum bot entra na reunião: Meetingly escuta o áudio do seu computador.

## Para que as pessoas usam

- **Entrevistas de emprego.** Perguntas comportamentais, técnicas e de RH respondidas com base no seu currículo e na descrição da vaga, que você cola uma vez em *Instructions*.
- **Entrevistas de programação.** A análise de tela lê a tarefa na tela (LeetCode, HackerRank, CoderPad, Codility ou um editor compartilhado) e responde com uma abordagem e código.
- **Vendas e chamadas com clientes.** A resposta para a pergunta de um cliente enquanto ele ainda está falando, e um relatório com próximos passos depois.
- **Reuniões e aulas.** Uma transcrição ao vivo em 28 idiomas, perguntas sugeridas e um resumo com decisões e itens de ação.

## Duas formas de usar

**Conta gratuita.** Clique em *Cadastre-se grátis* no painel: 50 respostas de IA por semana, sem cartão. Instructions (seu currículo, a descrição da vaga), configurações e relatórios de reuniões ficam no seu [painel web](https://account.meetinglyai.com) e são sincronizados com todos os computadores.

| | Grátis | Lite | Pro |
|---|---|---|---|
| Preço | $0 | $9.99 / mês | $19.99 / mês |
| Respostas | 50 por semana | 150 por dia | 300 por dia |
| Resposta automática (responde às perguntas conforme são feitas) | — (pressione Responder) | Incluído | Incluído |
| Análise de tela | 3 por dia | 15 por dia | 50 por dia |
| Sugestões ao vivo | Cerca de 30 minutos por dia | Cerca de 2 horas por dia | Cerca de 4 horas por dia |
| Relatórios de reuniões | 1 por dia | 5 por dia | 20 por dia |
| Computadores | 1 | 1 | 2 |

Pague com cartão, ou com SBP ou cripto, na [página de planos](https://account.meetinglyai.com/dashboard/plan). Publique sobre o Meetingly e ganhe Pro grátis: veja a [recompensa para criadores](https://meetinglyai.com/creators/).

**Sua própria chave, sem conta.** Abra o menu do Meetingly (o ícone na bandeja ao lado do relógio) e escolha *Use your own API key…*, selecione um provedor, cole uma chave e escolha um modelo. As respostas vão direto do seu computador para esse provedor; nada passa pelos servidores do Meetingly, e não há limites além dos do seu provedor.

| Provedor | Endereço da API | Chave |
|---|---|---|
| OpenAI | `https://api.openai.com/v1` | de platform.openai.com |
| OpenRouter | `https://openrouter.ai/api/v1` | de openrouter.ai |
| AI/ML API | `https://api.aimlapi.com/v1` | de aimlapi.com |
| Ollama (totalmente local) | `http://localhost:11434/v1` | nenhuma |
| Qualquer coisa compatível com OpenAI (LM Studio, vLLM, LiteLLM…) | seu endereço `/v1` | se precisar de uma |

A versão 1.2.3 exige um chaveiro seguro do sistema operacional antes de salvar uma chave de API. Chaves existentes em texto simples migram quando o armazenamento seguro está disponível; um chaveiro indisponível não apaga a configuração salva. A análise de tela precisa de um modelo que aceite imagens.

## Meetingly vs Cluely, Pluely, Interview Coder, Final Round AI, LockedIn AI e Parakeet AI

| | **Meetingly** | Cluely | Pluely | Interview Coder | Final Round AI | LockedIn AI | Parakeet AI |
|---|---|---|---|---|---|---|---|
| Preço | **Grátis**, Lite $9.99, Pro $19.99 / mês | Plano grátis, Pro $19.99 / mês | Grátis com suas próprias chaves, Pro a partir de $15 / mês, $120 vitalício | $299 / mês ou $799 vitalício | Pro a partir de $25 / mês | $54.99 / mês ou $39.99 / mês com cobrança a cada 3 meses | €129.90 / mês ou créditos |
| Respostas gratuitas de IA sem sua própria chave | **50 por semana** | "Respostas de IA limitadas" | — | Nenhuma: a IA exige uma assinatura | Nenhuma: sessões ao vivo exigem Pro | — | Uma sessão de 10 minutos |
| Oculto no compartilhamento de tela | **Todos os planos; aplicam-se limitações do sistema operacional e do método de captura** | Apenas Pro + Undetectability, US$ 149,99 / mês | Todos os planos | Todos os planos | Pro | — | Planos pagos |
| Linux | **AppImage e .deb** | — | .deb | — | — | — | Apenas no Chrome |
| Open-source | **Apache-2.0** | — | GPL-3.0 | — | — | — | — |
| Use sua própria chave de API | **OpenAI, OpenRouter, Ollama…** | — | Sim | — | — | — | — |
| Reconhecimento de fala no seu computador | **Sim, 28 idiomas** | — | — | — | — | — | — |

<sub>Dos próprios sites de cada produto (<a href="https://cluely.com/pricing">cluely.com/pricing</a>, <a href="https://pluely.com/pricing">pluely.com/pricing</a>, <a href="https://www.interviewcoder.co">interviewcoder.co</a>, <a href="https://www.finalroundai.com/pricing">finalroundai.com/pricing</a>, <a href="https://www.lockedinai.com/pricing">lockedinai.com/pricing</a>, <a href="https://www.parakeet-ai.com/pricing">parakeet-ai.com/pricing</a>), 5–11 de outubro de 2026. — significa que não é mencionado lá.</sub>

<div align="center">
<img src="docs/transcript.jpg" width="720" alt="Live transcript with You and Them separated, and suggested questions" />
</div>

## Como funciona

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

O áudio é processado no seu computador quando a transcrição local está selecionada. Ao escolher a transcrição na nuvem, o áudio é enviado ao Deepgram por meio do relay. As respostas da IA usam o texto relevante da transcrição, as perguntas e as capturas de tela solicitadas: por meio do relay/provedor hospedado ou diretamente pelo seu próprio endpoint. A sincronização de contas conectadas usa um fluxo de dados separado.

## Notas de instalação

Os instaladores ainda não têm assinatura de código, então a primeira execução pede uma vez:

- **Windows:** o SmartScreen diz que o app não é reconhecido. Clique em *Mais informações* e depois em *Executar assim mesmo*.
- **macOS:** abra Ajustes do Sistema → Privacidade e Segurança e clique em *Abrir Mesmo Assim*. Mantenha o app em Aplicativos para que ele possa se atualizar sozinho.
- **Linux:** `chmod +x Meetingly-linux.AppImage` e execute, ou instale o .deb.

## Desenvolvimento

Desde a versão 1.3.5, o aplicativo para desktop é escrito em Rust ([Tauri 2](https://tauri.app)): captura de áudio, reconhecimento de fala no dispositivo, solicitações de IA, sincronização da conta, janelas e atualizações. A interface usa o mesmo código React renderizado na visualização web do sistema.

```bash
cd app
npm install
npm run fetch:asr                               # speech engine for your platform
npx vite build --config vite.tauri.config.mts   # the interface
cd src-tauri
cargo run                                       # the app
```

| Comando | O que faz |
|---|---|
| `cargo test --lib` (em `app/src-tauri`) | Testes unitários em Rust, incluindo os testes de resposta automática |
| `IGPT_SMOKE=1 MEETINGLY_USER_DATA=<temp folder> cargo run` | Inicia o aplicativo com um perfil temporário, verifica janelas, transcrição, IA e capturas de tela e encerra |
| `npx @tauri-apps/cli build` | Gera o instalador para este computador (todas as plataformas são compiladas no GitHub Actions) |
| `npm test` | Testes da interface e do código compartilhado |

```
app/src-tauri/  desktop app: Rust, Tauri 2, transcribe.cpp for on-device speech
app/src/        its interface: React 19, Vite 8, TypeScript, Tailwind
app/electron/   the previous Electron app (Linux 1.3.4, and the 1.3.5 update that moves Windows installs to Rust)
relay/          the small Node service behind the hosted plans (holds the API keys, picks the model per task)
docs/           images for this page
```

## FAQ

### Meetingly é gratuito?

Sim. O plano gratuito oferece 50 respostas de IA por semana, sem cartão, em um computador. Com sua própria chave de API, não há nenhum limite do Meetingly. O código é aberto sob a licença Apache-2.0.

### Meetingly é uma alternativa ao Cluely?

Sim. Ele faz o mesmo trabalho (respostas ao vivo em uma sobreposição durante uma chamada), é open-source, também roda no Linux, fica oculto no compartilhamento de tela no plano gratuito e funciona com sua própria chave de API ou um modelo local.

### Funciona com Zoom, Google Meet e Microsoft Teams?

Sim, e com qualquer outro aplicativo de chamadas. O Meetingly captura o áudio do seu computador (loopback no Windows, uma captura de áudio no macOS 14.6 ou posterior e dispositivos de monitoramento PulseAudio no Linux), então nada entra na reunião e o outro lado não vê nenhum bot.

### Ele fica oculto no compartilhamento de tela? É indetectável?

No Windows e macOS, as janelas usam a proteção contra captura de tela do sistema operacional, então compartilhamentos de tela e gravações normalmente as deixam de fora. Alguns métodos de captura ainda podem incluí-las, Linux não tem essa proteção e Meetingly não foi feito para contornar software de monitoramento. Nenhuma ferramenta pode prometer honestamente ser indetectável.

### Ele pode ajudar em entrevistas de programação?

Sim. A análise de tela faz uma captura de tela apenas quando você pressiona, lê a tarefa (LeetCode, HackerRank, CoderPad, Codility ou qualquer editor) e responde com uma abordagem e código. Com sua própria chave, escolha um modelo que aceite imagens.

### Posso usá-lo apenas para transcrição, sem AI?

Sim. Pressione Listen e o Meetingly transcreve a chamada no seu computador em 28 idiomas, sem limite de tempo, e salva cada sessão como um arquivo .txt em *Documents/Meetingly*. As sugestões ao vivo e a resposta automática começam desativadas; a única etapa de AI executada automaticamente é o relatório no final de uma reunião.

### Ele pode rodar totalmente offline?

O reconhecimento de fala já é executado no seu computador: NVIDIA Nemotron (cerca de 560 MB) e o modelo que reescreve cada frase no idioma da sua reunião (550 a 650 MB), cada um baixado uma única vez. Direcione as respostas para um modelo local do Ollama e nada sairá do seu computador.

### Quais idiomas ele suporta?

28, tanto para transcrição quanto para respostas: inglês, árabe, búlgaro, chinês, croata, tcheco, dinamarquês, holandês, estoniano, finlandês, francês, alemão, hindi, húngaro, italiano, japonês, coreano, norueguês, polonês, português, romeno, russo, eslovaco, espanhol, sueco, turco, ucraniano e vietnamita.

### Onde meus dados são armazenados?

Transcrições e relatórios são salvos no seu computador. Com uma conta gratuita, suas instruções, configurações e relatórios de reuniões também sincronizam com seus outros computadores. O áudio não é armazenado. Detalhes: [política de privacidade](https://meetinglyai.com/privacy).

Para manter as reuniões fora dos nossos servidores, ative *Keep meetings on this computer* na aba Configurações do app: a transcrição é executada no seu computador, nenhum relatório da reunião é criado e as reuniões não são sincronizadas com sua conta. Apenas as respostas e perguntas sugeridas que você usar são enviadas à IA.

## Créditos

O reconhecimento de fala no dispositivo é executado por meio do [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) com o [NVIDIA Nemotron 3.5 ASR Streaming](https://huggingface.co/handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf) (OpenMDW-1.1), o [Parakeet Ultra](https://huggingface.co/moondream/parakeet-ultra) da Moondream (CC-BY-4.0) e o [Qwen3-ASR](https://huggingface.co/Qwen/Qwen3-ASR-0.6B) da equipe do Qwen, Alibaba (Apache-2.0).

## Contribuindo

Contribuições são bem-vindas; veja [CONTRIBUTING](.github/CONTRIBUTING.md). Problemas de segurança: [SECURITY](.github/SECURITY.md).

Se o Meetingly te ajuda, uma ⭐ ajuda outras pessoas a encontrá-lo.

## Patrocinador

O plano gratuito do Meetingly roda na **[AI Prime Tech](https://aiprimetech.io)**, um gateway de API de AI para modelos Claude, Codex e GPT: acesso barato à API Claude e à API Codex com uma única chave, pré-pago ou em um plano por tempo, com guias de configuração para Claude Code e Codex CLI.

<div align="center">
<sub>Licenciado sob Apache-2.0.</sub>
</div>
