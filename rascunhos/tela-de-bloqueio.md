# Tela de bloqueio "Maré" (guardada para depois)

Combinado com o dono do projeto em 29/12/2026.

**Visual** (aprovado no vídeo): a maré sobe por cima da área de trabalho, cobre tudo e, quando baixa, deixa um
relógio de vidro flutuando acima da água, que reflete o papel de parede. Os números são desenhados por nós e um
escorre para o outro quando vira o minuto. O mouse faz ondas. Cartão de música e dica no pé da tela. O relógio fica
com um espaço claro até a água (56 unidades), porque colado nela não ficou bom.

**Duas partes, cada uma com o seu botão de ligar:**
1. *Bloquear pelo Cais* (menu, Ctrl+Alt+L ou depois de um tempo parado): a Maré animada. Para sair, o próprio
   Windows pede o PIN (`UserConsentVerifier`); o Cais nunca vê a senha.
2. *Windows+L e ao ligar*: a tela do Windows, com uma foto que o Cais faz do papel de parede com a água.
   O Windows só deixa trocar a foto; mexer por dentro daquela tela pode trancar a pessoa para fora.

**Como**: processo só dela (`Cais.exe --mare tela|ver|foto|foto-volta`), Direct3D 11 + DirectComposition.
Qualquer sinal estranho (Ctrl+Alt+Del, outra janela na frente, processo encerrado à força) chama `LockWorkStation`.
O processo principal vigia o da tela e vice-versa.

**Ajustes**: ligar, pedir PIN, tempo parado (nunca por padrão), música, tamanho, grossura, distância da água, ondas,
foto na do Windows (desligada por padrão), "Ver agora".

Prontos neste ramo, ainda sem compilar: `src/mare.hlsl` (desenho), `src/mare.rs` (placa de vídeo e movimento da
água), `src/numeros.rs` (algarismos). Falta `src/bloqueio.rs` (janela, teclado, PIN), a aba de ajustes e os testes.
