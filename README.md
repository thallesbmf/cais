# Cais

Uma ilha no alto da tela e uma dock embaixo, para o Windows 11. Feito em Rust, sem nada para instalar: um `.exe` só.

![Prévia da ilha](recursos/previa.png)

## O que já faz

- **Ilha**: data e hora, rede, volume, bateria (em notebook) e a música que está tocando.
- **Painéis** que crescem da própria ilha: calendário, música, central de controle, som e ajustes.
- **Volume** com a roda do mouse em cima da ilha. O botão do meio silencia.
- **Recolhe** em uma linha fina quando uma janela ocupa o lugar dela. Encostar o mouse no alto da tela traz de volta.
- **Dock** com seus apps, onda de zoom, vidro fosco, menu e lixeira. A barra do Windows fica escondida e volta sozinha quando o Cais fecha.
- **Menu Iniciar** próprio, com busca de apps, arquivos e ajustes. Abre no botão da dock e na tecla Windows.
- **Bolinhas** no lugar de minimizar, maximizar e fechar, com ordem, cor e tamanho à sua escolha.
- **Arquivos**: uma janela própria, com favoritos, discos, busca e as mesmas bolinhas. Abre pela dock e por Windows+E.
- **Ponteiro do mouse** próprio, que balança no movimento, encolhe no clique e cresce quando você sacode. Parado, ele brinca: dança, pesca, solta pipa, dorme... são 32 números.
- **Alt+Tab** próprio, com a miniatura viva de cada janela ou só os ícones.
- **Volume de cada programa**: no painel de som, ou girando a roda do mouse em cima do ícone na dock.
- **Notificações** saindo da própria ilha, com foto, texto e botão para copiar códigos. Um sininho guarda as que chegaram, com o *Não incomodar* do Windows junto.
- **Widgets** na área de trabalho: bateria (notebook, fones, mouse, controles e até o iPhone), relógio, calendário e música.
- **Número de mensagens** em cima dos ícones da dock (Discord, WhatsApp, Telegram...).
- **Wi-Fi e Bluetooth** com listas próprias, e o aviso de volume na ilha.
- **Bandeja**: os ícones dos programas (Discord, Steam...) ficam na setinha da ilha.
- **Some** quando um jogo ou vídeo está em tela cheia.

Clique com o botão direito na ilha para abrir os ajustes e para sair.

## Como usar

Baixe o `Cais.exe` em [Releases](../../releases) e abra. O app ainda não tem assinatura digital, então o Windows pode mostrar um aviso azul: clique em **Mais informações** e depois em **Executar assim mesmo**.

Os ajustes e o diário ficam em `%LOCALAPPDATA%\Cais`. O app não envia nada para a internet. As notificações são lidas do próprio Windows, e o que elas dizem não é gravado em lugar nenhum. Do teclado, ele só repara se a tecla Windows foi apertada sozinha, no Windows+E, no Alt+Tab e nas teclas de volume; as outras não são guardadas nem olhadas.

## Como compilar

Precisa do [Rust](https://rustup.rs) e das ferramentas de C++ do Visual Studio.

```
cargo build --release
```

O programa sai em `target\release\cais.exe`.

## Créditos

- Ideia inspirada no [Mac Island & Dock](https://github.com/cesarkali), de caliberda. As brincadeiras do ponteiro têm a ideia do [Animated Dynamic Cursor](https://github.com/Deepma1ya), de Deepma1ya. O código do Cais foi escrito do zero.
- Ícones: [Phosphor Icons](https://phosphoricons.com) (MIT). Desenho: [tiny-skia](https://github.com/linebender/tiny-skia) (BSD). As licenças estão em `recursos/LICENCAS-DE-TERCEIROS.txt`.
