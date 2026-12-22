# Obsidiana

[English](README.md) · [Histórico](CHANGELOG.md) · [Resultados](docs/validation.md) · [Como contribuir](CONTRIBUTING.md) · [Relatar um erro ou sugerir uma melhoria](https://github.com/AshBergamo/Ilha/issues/new/choose)

Uma ilha no topo do Windows para controlar áudio e mídia, consultar baterias e desempenho, usar temporizadores e receber avisos. Passe o mouse pelo centro da borda superior para abrir. Afaste o ponteiro para recolher.

> **Como foi criada**
>
> Inteligência artificial escreveu **100% do código próprio original** e produziu a documentação inicial. O humano idealizou a Obsidiana, dirigiu e controlou a IA, avaliou os resultados e tomou as decisões do projeto. Essa declaração descreve a implementação original. O trabalho de terceiros mantém seus créditos e licenças. Contribuições humanas e assistidas por IA são bem-vindas.

![Principal com volume, microfone, bateria de dois dispositivos e calendário](docs/images/home-pt-BR.png)

*Prévia exportada pelo renderizador nativo a 150% com dados fictícios. Neste exemplo, o aplicativo simula um computador sem o Codex detectado.*

## Instalar no Windows x64

**A Obsidiana 1.0.0 não tem assinatura digital.** O Windows pode avisar que o editor é desconhecido ou bloquear o aplicativo. Mantenha o SmartScreen e o antivírus ativos. Se houver bloqueio ou o hash for diferente, pare. As atualizações são instaladas manualmente.

O alvo é Windows 10 a partir da compilação 17763 e Windows 11 x64. Veja as configurações verificadas na [matriz de testes](docs/validation.md). Rust, conta do Codex e monitor de hardware são dispensáveis para usar a Ilha.

**Temperatura da CPU (opcional).** O Core Temp não vem no instalador nem no ZIP portátil. Se a aba **Desempenho** já mostra a temperatura da CPU, você não precisa instalar nada. Se aparecer `—`, você pode instalar o [Core Temp da ALCPU](https://www.alcpu.com/CoreTemp/) separadamente e mantê-lo aberto com a memória compartilhada habilitada. Em PCs compatíveis com um único soquete, a Obsidiana mostra a temperatura do núcleo mais quente informada pelo Core Temp.

1. Abra as [versões oficiais](https://github.com/AshBergamo/Ilha/releases). Se a 1.0.0 ainda não aparecer com os anexos, ela está em preparação. A [Beta sem assinatura](https://github.com/AshBergamo/Ilha/releases/tag/v0.23.0-beta.1) é uma prévia separada.
2. Em **Assets**, escolha o instalador x64 ou o ZIP portátil. Antes de abrir, compare o SHA-256 com a linha do mesmo arquivo na lista `-SHA256.txt` dessa versão. No PowerShell, na pasta de download, use o comando abaixo com o nome do arquivo baixado. O hash confirma se o arquivo corresponde à lista. Ele não identifica o editor.

   ```powershell
   Get-FileHash -Algorithm SHA256 -LiteralPath ".\Obsidiana-1.0.0-x64-Setup.exe" | Select-Object -ExpandProperty Hash
   ```

3. Saia da cópia em uso pela bandeja e faça uma cópia de segurança de `%LOCALAPPDATA%\IlhaPessoal`. Execute o instalador como usuário comum. Iniciar com o Windows é opcional. Para usar a versão portátil, extraia **todo o ZIP** numa pasta nova e abra `Obsidiana.exe`.
4. Passe o ponteiro pelo topo central. **Ctrl + Alt + I** chama a Ilha quando o Windows permite. Se o atalho já estiver ocupado, confira a tecla atribuída na bandeja. J e K são alternativas. Tela cheia exclusiva ou cursor preso podem limitar o acesso.
5. Abra **Sistema → Ajustes** ou use o menu da bandeja se tiver ocultado Sistema. Entre em **Abas visíveis** ou **Preferências e atividades**. O idioma acompanha o Windows e pode ser alterado para português ou inglês.

![Preferências de recursos, idioma, telas, atualizações e diagnóstico local](docs/images/options-pt-BR.png)

## O que aparece no seu PC

| Área | Como funciona |
|---|---|
| Principal e Sistema | Ajuste saída, microfone e volume dos aplicativos. Dê apelidos locais aos periféricos detectados. Um nível válido abaixo de 20% pode gerar um aviso até a carga se recuperar. Alguns dispositivos não informam a porcentagem. |
| Música | Controle o Spotify ou outra sessão publicada pelo Windows. Capa, duração e avanço dependem do reprodutor. |
| Desempenho | Fixe a barra e escolha métricas. Leituras ausentes de temperatura ou FPS ficam indisponíveis. O perfil automático economiza recursos na bateria, em jogos ou com painéis espelhados. |
| Codex | O modo automático detecta o pacote do aplicativo mesmo fechado. A atividade depende de hooks aprovados. Os limites dependem da conta local. Sempre mostrar e Ocultar têm prioridade sobre a detecção. |
| Temporizadores e clima | Use uma contagem ou sessão de foco. Escolha uma cidade brasileira para a previsão opcional. O calendário pode ler um arquivo `agenda.ics` local. |
| Telas e avisos | Escolha a principal, fixe em um monitor, acompanhe a janela ativa ou use cópias compactas em todas as telas. Passe o mouse para mover o painel interativo. Cada aviso aparece uma vez e pode ter destino próprio. |

**Ajustes → Integrações** abre guias locais bilíngues para [Codex](integracoes/codex.html), [downloads](integracoes/downloads.html), [temperatura da CPU](integracoes/cpu.html), [FPS](integracoes/fps.html) e [mídia](integracoes/media.html). Você escolhe os passos. O PresentMon opcional depende de eventos compatíveis. A Obsidiana não instala drivers nem leitores privilegiados.

## Dados, atualizações e remoção

- A interface dispensa captura de tela ou de janelas. Num perfil novo, o acesso às notificações do Windows começa desligado. Ative em **Sistema → Avisos** e confira os filtros e as prévias. Os avisos temporários deixam o clique atravessar.
- A pasta `%LOCALAPPDATA%\IlhaPessoal` é compartilhada pelas versões instalada e portátil. O arquivo de preferências anterior é mantido na migração. Só uma instância roda por sessão do Windows.
- O clima envia a cidade escolhida e suas coordenadas ao Open-Meteo. **Ajustes → Preferências e atividades → Atualizações** consulta o GitHub Releases sem credenciais. O padrão é Estável. Selecione Desativado para interromper consultas ou Beta para incluir prévias. A versão 1.0.0 pode avisar e abrir a página de uma atualização. Baixe e instale a nova versão manualmente seguindo os passos acima.
- O diagnóstico mostra um resumo local. Após confirmação, o navegador abre um rascunho no GitHub com os dados exibidos. Revise antes de publicar. Uma issue pode ficar pública. Consulte a [política de segurança](SECURITY.md).
- Antes de remover ou mover uma cópia, desfaça os conectores opcionais pelos respectivos guias. Saia pela bandeja. Use **Aplicativos instalados** para a instalação normal ou remova a pasta extraída da portátil. O perfil fica preservado. Os links de desenvolvimento se referem à árvore do código-fonte. Veja [instalação e recuperação](installer/README.md).

## Compilar

Use Git, Rust estável para `x86_64-pc-windows-msvc`, ferramentas de compilação C++ do Visual Studio e Windows SDK. Os comandos abaixo compilam a branch main atual. Para reproduzir uma versão publicada, selecione a tag exata antes de compilar.

```powershell
git clone --branch main https://github.com/AshBergamo/Ilha.git Obsidiana
Set-Location Obsidiana
cargo build --release --locked
cargo test --locked
.\target\release\ilha.exe
```

O último comando abre a versão interativa de desenvolvimento. Para incluir ícone, dados da versão, conectores e guias, use o [script de empacotamento](installer/README.md). Consulte [validação](docs/ai/VALIDATION.md) para os testes sem interação. Para contribuir, leia [AGENTS.md](AGENTS.md) e o [mapa de módulos](docs/ai/PROJECT_MAP.md).

## Licença

O código próprio usa a [GNU GPL versão 3 somente](LICENSE). Ao compartilhar o pacote, inclua o código-fonte correspondente. Os [créditos de terceiros](NOTICE.md) detalham fontes, bibliotecas, dados e componentes opcionais.
