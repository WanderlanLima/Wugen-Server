# Wugen Server para Android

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

## Limites

- O endereço muda a cada início. O Quick Tunnel é destinado a testes e não tem
  garantia de disponibilidade.
- As partidas usam WebSocket, porque o túnel não transporta UDP.
- O servidor só escuta em `127.0.0.1`: ninguém entra pela rede local.
- Desinstalar o app apaga as contas e o ranking do servidor. Antes, use
  **Fazer backup**; **Restaurar backup** traz tudo de volta, também em outro
  celular. O arquivo contém a chave que identifica o servidor: não o divulgue.

## Licenças de terceiros

O APK inclui o rugen-server (MIT ou Apache-2.0) e o cloudflared (Apache-2.0).
