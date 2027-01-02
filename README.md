# Cais

Uma ilha no alto da tela e uma dock embaixo ou em um dos lados, para o Windows 11. Feito em Rust, sem nada para instalar: um `.exe` só.

![Prévia da ilha](recursos/previa.png)

## O que já faz

- **Ilha**: data e hora, rede, volume, bateria (em notebook) e a música que está tocando.
- **Painéis** que crescem da própria ilha: calendário, música, central de controle, som e ajustes.
- **Volume** com a roda do mouse em cima da ilha. O botão do meio silencia.
- **Recolhe** em uma linha fina quando uma janela ocupa o lugar dela. Encostar o mouse no alto da tela traz de volta.
- **Dock** com seus apps, onda de zoom, vidro fosco, menu e lixeira. Fica embaixo, na esquerda ou na direita. A barra do Windows fica escondida e volta sozinha quando o Cais fecha.
- **Menu Iniciar** próprio, com busca de apps, arquivos e ajustes. Abre no botão da dock e na tecla Windows.
- **Bolinhas** no lugar de minimizar, maximizar e fechar, com ordem, cor e tamanho à sua escolha.
- **Arquivos**: uma janela própria, com favoritos, discos, busca e as mesmas bolinhas. Mostra o que ocupa espaço no disco, da maior pasta para a menor. Abre pela dock e por Windows+E. Ela também fica no lugar das janelas de **Abrir** e **Salvar como** dos outros programas.
- **Ponteiro do mouse** próprio, que balança no movimento, encolhe no clique e cresce quando você sacode. Parado, ele brinca: dança, pesca, solta pipa, dorme... são 32 números.
- **Alt+Tab** próprio, com a miniatura viva de cada janela, só os ícones, ou em 3D: as janelas saem voando do lugar e ficam em pé, viradas para a escolhida.
- **Windows+Tab** próprio: todas as janelas se espalham na tela, vivas, sem uma cobrir a outra. Clique em uma, ou digite parte do nome. As áreas de trabalho ficam no alto, e as minimizadas, embaixo: arraste uma janela até uma área para levá-la para lá, ou até o "+" para criar uma área só para ela. As miniaturas também se arrastam, de uma área para a outra ou de volta para esta.
- **Volume de cada programa**: no painel de som, ou girando a roda do mouse em cima do ícone na dock.
- **Notificações** saindo da própria ilha, com foto, texto e botão para copiar códigos. Um sininho guarda as que chegaram, com o *Não incomodar* do Windows junto.
- **Widgets** na área de trabalho: bateria (notebook, fones, mouse, controles e até o iPhone), relógio, calendário e música.
- **Faro**, um assistente com o Claude Haiku: responde perguntas, abre apps, acha arquivos, vê o que está enchendo o disco, muda o volume, marca lembretes e olha a tela quando você deixa. Fica na ilha ou, se você quiser, na tela, como um farolzinho. Usa a sua própria chave da API da Anthropic.
- **Claude trabalhando**: enquanto o Claude mexe no seu PC, uma luz corre pela beirada da tela, e a ilha mostra o ícone do app dele e o que ele está fazendo. Quando termina, a luz volta para a ilha com um som de pronto.
- **Tela de bloqueio** própria, desligada de fábrica: a maré cobre a tela e deixa um relógio de vidro em cima da água, que reflete o papel de parede. Para voltar, quem pede o PIN é o Windows.
- **Número de mensagens** em cima dos ícones da dock (Discord, WhatsApp, Telegram...).
- **Wi-Fi e Bluetooth** com listas próprias, e o aviso de volume na ilha.
- **Sons** curtos ao abrir a ilha, apertar um botão, ligar uma chave, abrir um app, maximizar uma janela e passar pelo Alt+Tab. Dá para trocar o som de cada coisa, mudar o volume ou desligar tudo. Em tela cheia eles ficam quietos.
- **Bandeja**: os ícones dos programas (Discord, Steam...) ficam na setinha da ilha.
- **Some** quando um jogo ou vídeo está em tela cheia.

Clique com o botão direito na ilha para abrir os ajustes e para sair.

## Como usar

Baixe o `Cais.exe` em [Releases](../../releases) e abra. O app ainda não tem assinatura digital, então o Windows pode mostrar um aviso azul: clique em **Mais informações** e depois em **Executar assim mesmo**.

Os ajustes e o diário ficam em `%LOCALAPPDATA%\Cais`. O app só usa a internet quando você pergunta algo ao Faro ou, se você colocar uma chave da OpenAI nos medidores, para ler quanto foi gasto lá no mês. Na conversa com o Faro vão para a API da Anthropic, com a sua chave: a conversa, a hora, o volume, a música que está tocando, as baterias e o que ele precisou olhar (nomes de janelas, de arquivos encontrados ou das maiores pastas). Uma foto da tela só vai quando você permite, uma de cada vez. A chave fica no seu computador, cifrada com a sua conta do Windows. Fechar janelas, abrir programas baixados e desligar o computador também pedem um sim antes.

As notificações são lidas do próprio Windows, e o que elas dizem não é gravado em lugar nenhum. Do teclado, ele só repara se a tecla Windows foi apertada sozinha, no Windows+E, no Windows+Tab, no Alt+Tab e nas teclas de volume; as outras não são guardadas nem olhadas.

A tela de bloqueio do Cais é um enfeite por cima de um computador ainda ligado na sua conta, e por isso ela é desconfiada: se outra janela entrar na frente, se alguém apertar Ctrl+Alt+Del ou se o Cais for encerrado, o Windows se tranca na hora. O PIN é pedido e conferido pelo Windows, e o Cais recebe só o sim ou o não. Para sair do computador por muito tempo, o Windows+L continua sendo a tranca mais forte.

## Quando o Claude trabalha no seu PC

Nos ajustes do Cais, aba **IA**, clique em **Conectar**. O app do Claude abre uma janela para instalar um complemento: clique em **Instalar**. Se em vez disso abrir uma pasta com o arquivo **Cais para o Claude**, instale por dentro do app do Claude: **Configurações › Aplicativo para desktop › Extensões › Gerenciar › Configurações avançadas › Instalar extensão…**, e escolha esse arquivo. A partir daí o próprio Claude avisa o Cais quando começa a mexer no seu PC, o que está fazendo e quando termina. O complemento só entrega essa linha de texto: não lê nada do computador e não usa a internet.

Quem não usa o app pode avisar por um arquivo: uma linha em `claude.txt`, na mesma pasta do `Cais.exe`, aparece na ilha e acende a luz, e o arquivo vazio apaga. Um recado sem novidade vale por 3 minutos, para a luz não ficar acesa à toa.

Claude é uma marca da Anthropic, que não faz nem apoia o Cais. O ícone que aparece na ilha é o do app instalado no seu computador, o mesmo da barra de tarefas; ele não vai junto com o Cais.

## WhatsApp

Opcional, em Ajustes, aba **Widgets**. Ao ligar, abre uma janela com o WhatsApp Web, e você entra lendo o QR code com o celular (**Aparelhos conectados › Conectar aparelho**). A ilha ganha um balão com o número de conversas novas, e as mensagens chegam como as outras notificações, mesmo com a janela fechada.

É a página oficial, aberta no WebView2, o navegador que vem no Windows 11. O Cais não põe nada dentro dela, não lê conversas e não manda mensagens: usa só o título da página e as notificações que ela mesma envia. A conta fica guardada em `%LOCALAPPDATA%\Cais\whatsapp`, e **Sair e apagar deste PC** tira tudo de lá; no celular, remova também o aparelho da lista. Com os avisos ligados, o navegador fica aberto em segundo plano e ocupa uns 300 MB de memória.

O Cais não tem ligação com o WhatsApp nem com a Meta.

## Recolher o aviso com a mão

Com uma notificação na tela, jogue a mão para cima na frente da câmera e ela se recolhe. Vem desligado: ligue em Ajustes, aba **Avisos**, e use **Testar a câmera** para acertar a sensibilidade.

A câmera só liga enquanto há um aviso na tela, com um desenho verde de câmera nele, e desliga logo depois. O Cais olha apenas o que se mexeu na imagem: não grava, não envia e não reconhece ninguém. O aviso recolhido continua na lista.

## Barra de música

Uma placa de vidro na lateral da tela, com um tocador próprio. Ela lê as músicas da sua pasta **Músicas** (MP3, M4A, FLAC, WAV, WMA, OGG e Opus), separa por pasta e por artista, e toca com capa, busca, misturar e repetir. O **+** ao lado de **Pastas** adiciona outra pasta.

Se quem está tocando é outro programa, como o Spotify ou o navegador, os botões embaixo controlam ele. Em **Atalhos** você põe sites, programas e playlists: no Spotify, copie o link da playlist e cole ali. O Cais não entra na sua conta do Spotify.

A bolinha na beirada recolhe a barra, os três pontos escolhem o lado da tela, e arrastando por um pedaço vazio ela sobe ou desce. Liga e desliga em Ajustes, aba **Widgets**.

## Medidores de IA

Ligue em Ajustes, aba **Widgets**. Cada anel mostra quanto já foi usado de uma IA, e a engrenagem embaixo da coluna cria, muda e apaga anéis.

- **Faro**: soma o que as respostas custaram desde a versão 0.16.0, pela tabela de preços do Haiku.
- **OpenAI API**: o gasto do mês, lido a cada 15 minutos com uma chave de administrador. Ela fica cifrada no seu computador.
- **Claude, ChatGPT, Perplexity e outras assinaturas**: elas não contam o limite para outros programas. Arraste a barra do cartão, ou gire a roda do mouse, para dizer quanto usou; no fim do período o anel volta a zero.

Quem usa o Claude Code pode deixar o anel do Claude se preencher sozinho. No `settings.json` dele, com o caminho do seu `Cais.exe`:

```json
"statusLine": { "type": "command", "command": "C:/Users/VOCE/AppData/Local/Programs/Cais/Cais.exe --uso-claude" }
```

Os números chegam enquanto o Claude Code está em uso. O Cais guarda só as duas porcentagens e a hora em que elas voltam.

## Como compilar

Precisa do [Rust](https://rustup.rs) e das ferramentas de C++ do Visual Studio.

```
cargo build --release
```

O programa sai em `target\release\cais.exe`.

## Créditos

- Feito por [Thalles Barros](https://github.com/thallesbmf).
- Ideia inspirada no [Mac Island & Dock](https://github.com/cesarkali), de caliberda. As brincadeiras do ponteiro têm a ideia do [Animated Dynamic Cursor](https://github.com/Deepma1ya), de Deepma1ya. O código do Cais foi escrito do zero.
- O jeito de perguntar a bateria ao mouse K-Snake X11 foi entendido com o [ksnake-x11-control](https://github.com/dluccz/ksnake-x11-control), de dluccz.
- Sons: [Interface Sounds](https://kenney.nl/assets/interface-sounds), do Kenney (CC0).
- Ícones: [Phosphor Icons](https://phosphoricons.com) (MIT). Desenho: [tiny-skia](https://github.com/linebender/tiny-skia) (BSD). As licenças estão em `recursos/LICENCAS-DE-TERCEIROS.txt`.
