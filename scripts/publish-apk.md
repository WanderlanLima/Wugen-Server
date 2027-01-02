# Publicar o APK à mão

Enquanto o repositório não tem o segredo `SERVER_KEYSTORE_BASE64`, o GitHub compila e
guarda o APK só como artefato (`wugen-server-apk`). Quem tem a chave assina e envia:

    apksigner sign --ks wugen-server.keystore app-debug.apk
    gh release upload apk Wugen-Server.apk --clobber

A chave mudou na versão 0.1.25: quem tem uma versão anterior no celular faz o backup no
aplicativo, desinstala, instala a nova e restaura.
