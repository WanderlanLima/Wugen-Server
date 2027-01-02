# Wugen Server

O servidor de Wugen para Android, Windows e Linux. Sobre os dois últimos, veja
[Windows e Linux](#windows-e-linux).

Protótipo que roda o [rugen-server](https://github.com/rugen-dev/rugen-server)
em um celular Android e cria um endereço público com o Quick Tunnel da
Cloudflare. No Wugen (ou no rugen do PC), abra ONLINE, toque em
**+ NOVO SERVIDOR** e cole o endereço.

Aberto no navegador, o mesmo endereço mostra uma página de convite com um botão
que abre `rugen://server/<host>` no Wugen. Com `?sala=CÓDIGO`, o link leva o
código da sala.

Com o servidor no ar, **Abrir no Wugen** entra nele neste celular e **Convidar**
envia o link aos amigos. No jogo, **CRIAR MEU SERVIDOR** (tela ONLINE) abre este
app por `wugenserver://open`.

## Baixar o APK

[Wugen-Server.apk](https://github.com/WanderlanLima/Wugen-Server/releases/download/apk/Wugen-Server.apk),
sempre da compilação mais recente da `main`.
Requer Android 10 ou mais novo, em aparelho ARM64.

## Compilar

Precisa de Linux x86_64, JDK 17, Gradle 8.10.2, Android SDK 35, NDK, Go e Rust.

```sh
rustup target add aarch64-linux-android
ANDROID_NDK_HOME=/caminho/do/ndk scripts/build-native.sh
gradle assembleDebug
```

As versões do servidor e do `cloudflared` ficam em `scripts/versions.env`.
As mudanças no servidor ficam em `patches/`:

- `0001`: a página de convite.
- `0002`: aviso de quem pediu revanche (`GET /room/{código}` leva `rematch`, a
  lista de contas que pediram).
- `0003`: opções da sala depois de criada (`POST /room/{código}/options`, só
  para o host; `GET /room/{código}` leva `can_edit`). Valem para a próxima luta.
- `0004`: cor do servidor (`RUGEN_COLOR`, um dos nomes de `ServerColor.kt`;
  `/health` leva `color`). O jogo só aceita os nomes que conhece, e o vermelho
  é do servidor oficial.
- `0005`: sala depois da partida rápida, para a revanche. Só quando os dois jogos
  pedem (`room: true` em `POST /queue`); a resposta da fila leva `rooms: true`.
  A sala é privada e usa o `code` da partida.
- `0006`: `rugen-server --announce <endereço>` publica o endereço atual, assinado
  com a chave do servidor (veja abaixo).
- `0007`: torneio completado com bots (`bots`: 1 fácil, 2 normal, 3 difícil, em
  `POST /room`; `/health` leva `bots: true`). Os bots ocupam as vagas vazias, como
  os últimos seeds, quando o jogo de todos os inscritos sabe lutar contra eles.
  Cada jogador luta contra o seu no próprio celular, vários ao mesmo tempo, e avisa
  o começo e o resultado em `POST /room/{código}/bot`; bot contra bot é sorteado na
  hora. O servidor confia no resultado que o jogo manda. Nada disso conta no
  ranking.
- `0008`: regras da luta (`RUGEN_FIGHT_RULES`, nomes separados por vírgula, os de
  `FightRules.kt`; vazio: as oficiais). `/health` leva `fight_rules`, e só entra
  em sala ou fila o jogo que manda `fight_rules: true`. Os nomes viajam no
  `engine` que cada jogador declara (`rugen 0.8.0-w1 rules:fury+parry`): regras
  diferentes não começam a luta, e quem assiste usa as mesmas.
- `0009`: desistir da revanche (`POST /room/{código}/rematch` com `on: false`;
  `GET /room/{código}` leva `can_unask: true`);
- `0010`: com `balanced` (Equilibrado) ou `free` (Livre) entre as regras da luta,
  o que a análise acha forte demais não bloqueia ninguém, nem o que ela bloqueou
  antes, nem a lista do servidor oficial. O que o dono do servidor bloqueia
  continua bloqueado, e também quem é barrado por perfil falso ou por luta fora de
  sincronia. Com `official` (Oficial) a análise vale como no servidor oficial, e o
  jogo leva a cópia ajustada de quem seria bloqueado.
  As regras também aceitam números no nome: os limites do Equilibrado que o dono
  mudou (`hit_300`, `combo_400`, `scene_600`, `stop_60`, ou `_off`; o que está no
  padrão não é enviado) e `catalog` (só lutadores do catálogo). Quem confere os
  dois são os jogos, não o servidor.
- `0011`: `RUGEN_DIRECT=1`, para o servidor sem túnel: o IP de quem entra é o da
  conexão, não o que o jogador escreve no cabeçalho. A página de convite aberta
  sem HTTPS mostra só o endereço para colar.
- `0012`: `--announce` aceita também `http://ip:porta`, para o modo Para todos.
- `0014`: cartão do jogador. `POST /v1/card` (`key`, `card`) guarda `color`,
  `back`, `frame` e `title`, só nomes de até 24 letras de `a-z 0-9 _`: nenhum
  texto escrito por um jogador chega a outro. `GET /v1/card/{conta}` devolve
  `profile`, `card` e `streak` (vitórias seguidas no ranked). Fica na tabela
  `player_cards`, criada na primeira abertura, e entra no backup.
- `0015`: níveis e recuperação de senha. `GET /v1/progress?key=` devolve XP,
  nível, três desafios do dia, um da semana e os prêmios do cartão. Nada disso é
  guardado: `progress.rs` calcula tudo das partidas decididas, então mudar uma
  regra muda também o passado de todos. O dia vira à meia-noite de Brasília, só
  as 5 primeiras lutas do dia com o mesmo adversário contam, e quem foge não
  ganha. `POST /v1/card` recusa prêmio que o jogador ainda não tem.
  `POST /v1/account/recovery` (`key`, `password`) cria um código, mostrado uma vez
  e guardado só como SHA-256; `POST /v1/account/recover` (`username`, `code`,
  `new_password`) troca a senha, gasta o código e sai dos outros aparelhos, com o
  mesmo limite de tentativas do login. `/health` leva `recovery: true`.
- `0016`: imagem no cartão. `POST /v1/card/image` (`key`, `image` em hexadecimal)
  guarda a imagem do jogador; vazia, tira. Só entra JPEG simples de 618x576 com até
  256 KB, que é o que o jogo recorta e grava (`src/picture.rs` confere o cabeçalho), e
  só de conta com usuário. `GET /v1/card/{conta}/image` entrega a quem pedir, e
  `/v1/card/{conta}` leva `image`, o nome dela (muda quando a imagem muda). Fica na
  tabela `card_images` e entra no backup. `rugen-server --remove-image <usuário>` tira.
- `0017`: vida das ranqueadas. `RUGEN_RANKED_LIFE` (1000 a 10000, de 500 em 500; sem
  ele, 1000) vale nas lutas da fila ranqueada. Partida rápida segue com 5000 e, nas
  salas, vale o que quem criou escolheu. No app e no programa fica em Regras da luta, na
  mesma linha salva (`life_2000`), e não vai em `RUGEN_FIGHT_RULES`: o jogo recusaria.
- `0018`: ranqueada mais rápida. A fila aceita ping somado de 150 ms, 300 depois de 2 s
  e qualquer um depois de 5 s; a diferença de pontos começa em 200 e abre 200 por
  segundo, até 2000. `POST /v1/bring` (`key`, `file`) deixa quem está na fila enviar
  antes o lutador que deve usar: um arquivo por conta, por 10 minutos, dentro do limite
  de envio de sempre. E uma luta da fila começa sem esperar as cópias no servidor quando
  os dois jogos dizem que têm e conferiram todos os arquivos (`checked` em `/ready`).
  Salas (quem assiste baixa daqui) e servidores que refazem lutas contestadas esperam.
- `0019`: salas abertas (`open: true` ao criar; `/health` leva `open_rooms: true`).
  Sem limite de pessoas nem de quem assiste, e várias lutas ao mesmo tempo:
  `POST /room/{código}/challenge` (`key`, `id`, `on`) chama alguém para lutar, e a
  luta começa quando os dois se chamaram. `GET /room/{código}` leva `open`, com o dono,
  as lutas (jogadores, lutadores, quem assiste) e os convites. A sala só acaba quando o
  último sai: sem o dono, outro assume. Jogos de antes disso não entram nela (409). O
  modo das regras aceita times, `classic+turns2` a `classic+tag4`: cada lado leva de 2 a
  4 lutadores (`partners` em `/matchup/{id}/pick`), todos conferidos como o primeiro.
  `RUGEN_LIVE_VIEWERS` sem valor passa a ser sem limite.

## Windows e Linux

O programa fica em `desktop/` (Rust, egui), com as mesmas opções e os mesmos
textos do app (`strings.xml`), e abre o `rugen-server` e o `cloudflared` que
estão na mesma pasta. O backup é o mesmo do Android, nos dois sentidos.

Os jogadores entram de quatro jeitos:

- **Túnel**: como no Android.
- **Direto**: sem túnel. O programa pede ao roteador (UPnP) a porta, TCP e UDP, e
  a devolve ao parar. Precisa de IP público; os jogadores veem o IP e não há HTTPS.
- **Para todos**: como no Direto, mas quem tem o jogo vê o servidor na lista sem
  receber endereço nenhum, e o IP não aparece nas telas nem no registro. O
  programa publica o endereço assinado com a chave do servidor (abaixo), olha a
  cada 2 minutos se o IP mudou (STUN) e publica o novo. O jogo só procura os
  servidores de `servidores.json`, na release `conteudo` do Wugen-conteudo:
  `{"servers":[{"key":"<código do servidor>","name":"<nome>"}]}`.
  O registro publicado é público: isso tira o IP das telas, não o torna secreto.
- **Mesma rede**: só o Wi-Fi ou o cabo.

O endereço novo a cada início (abaixo) só é publicado nos modos Túnel e Para todos.

**Nova senha para um jogador** cria uma senha provisória para quem perdeu a senha e
o código (`rugen-server --reset-password`), com o servidor ligado ou não. O app do
Android ainda não tem esse botão.

**Remover a imagem de um jogador** tira a imagem do cartão dele para todo mundo
(`rugen-server --remove-image`), com o servidor ligado ou não. Ele pode pôr outra. O app
do Android também ainda não tem esse botão.

O programa se atualiza sozinho (`desktop/src/update.rs`): ao abrir e a cada 6
horas lê `desktop.txt` na release `desktop` (versão, SHA-256 e tamanho de cada
arquivo), baixa o do seu sistema, confere e troca os arquivos da própria pasta
quando nenhum servidor está ligado. Com o servidor no ar, espera ele parar ou o
botão **Atualizar agora**. Só um número maior em `desktop/Cargo.toml` conta como
versão nova: suba-o a cada envio que deva chegar a quem já tem o programa.
`wugen-server --update` atualiza sem abrir a janela.

`scripts/build-desktop.sh` compila para o sistema em que roda (x86_64; com `32`,
para computadores de 32 bits, i686) e deixa o arquivo em `dist/`. O GitHub Actions (`desktop.yml`) faz isso nos dois sistemas a
cada envio para a `main` e publica em `releases/download/desktop/`. A página de
download é `docs/index.html`, para o GitHub Pages (main, pasta `/docs`).

Testes com os programas de verdade:
`WUGEN_SERVER_BIN=<pasta deles> cargo test -- --include-ignored`.

## Endereço novo a cada início

Com o túnel no ar, o app publica o endereço atual na rede do
[Pkarr](https://github.com/pubky/pkarr) e repete a cada 30 minutos. Quando um
servidor salvo não responde, o Wugen procura por ali, confere a assinatura e só
troca o endereço se o servidor novo provar a mesma chave.

- É público: quem conhece a chave do servidor (todo jogador que já entrou nele)
  acha o endereço atual. Os sites que recebem o recado veem o IP do celular.
  Nomes, contas e lutas não são publicados.
- O link de convite continua valendo para a primeira vez, ou se isso falhar.

## Limites

- O endereço muda a cada início (o jogo acha o novo sozinho). O Quick Tunnel é destinado a testes e não tem
  garantia de disponibilidade.
- As partidas usam WebSocket, porque o túnel não transporta UDP.
- No Android, o servidor só escuta em `127.0.0.1`: ninguém entra pela rede local.
- Desinstalar o app apaga as contas e o ranking do servidor. Antes, use
  **Fazer backup**; **Restaurar backup** traz tudo de volta, também em outro
  celular. O arquivo contém a chave que identifica o servidor: não o divulgue.

## Licenças de terceiros

O APK e os pacotes de Windows e Linux incluem o rugen-server (MIT ou Apache-2.0) e o cloudflared (Apache-2.0).
