//! UI copy only. Protocol constants, user data and OS-provided names bypass this catalog.
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    Windows,
    Portuguese,
    English,
}

#[cfg(windows)]
impl Language {
    fn resolve(self, lang_id: u16) -> bool {
        match self {
            Self::Windows => lang_id & 0x3ff != 0x16,
            Self::English => true,
            Self::Portuguese => false,
        }
    }
    pub fn activate(self) {
        let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
        ENGLISH.store(self.resolve(id), Ordering::Relaxed);
    }
    pub fn next(self) -> Self {
        match self {
            Self::Windows => Self::Portuguese,
            Self::Portuguese => Self::English,
            Self::English => Self::Windows,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Windows if english() => tr("Windows · inglês"),
            Self::Windows => tr("Windows · português"),
            Self::Portuguese => "Português (Brasil)",
            Self::English => "English",
        }
    }
}

pub fn tr(source: &'static str) -> &'static str {
    if english() {
        translate(source)
    } else {
        source
    }
}

fn translate(source: &'static str) -> &'static str {
    match source {
        "  ·  oculta" => "  ·  hidden",
        " · Pico" => " · Peak",
        " · mudo" => " · muted",
        ", Nenhuma mídia em reprodução" => ", Nothing playing",
        ", com compromissos" => ", with events",
        ", consultando limites" => ", checking limits",
        ", limites indisponíveis" => ", limits unavailable",
        ", selecionada" => ", selected",
        ", selecionado" => ", selected",
        "30 s   ·   Adaptadores físicos, incluindo a rede local" => {
            "30 s   ·   Physical adapters, including local traffic"
        }
        "A lista será atualizada ao conectar um periférico" => {
            "Connect a peripheral to refresh this list"
        }
        "A sessão do Windows recusou o comando de mídia." => {
            "Windows refused the playback command."
        }
        "A sessão recusou a posição solicitada." => "This session refused to seek.",
        "Abas visíveis" => "Tab visibility",
        "Abra a Ilha pela bandeja e escolha outro atalho." => {
            "Open Obsidiana from the tray and choose another shortcut."
        }
        "Abrir aba Clima" => "Open Weather",
        "Abrir aba Codex" => "Open Codex",
        "Abrir aba Desempenho" => "Open Performance",
        "Abrir aba Música" => "Open Music",
        "Abrir aba Principal" => "Open Home",
        "Abrir aba Sistema" => "Open System",
        "Abrir aba Tempo" => "Open Timers",
        "Abrir ajustes da Ilha" => "Open Obsidiana settings",
        "Abrir/recolher ilha" => "Expand or collapse Obsidiana",
        "Adaptador indisponível" => "Adapter unavailable",
        "Adicionar 1 minuto" => "Add 1 minute",
        "Adicionar 5 minutos" => "Add 5 minutes",
        "Agenda indisponível" => "Calendar unavailable",
        "Agenda inválida" => "Invalid calendar",
        "Agenda local" => "Local calendar",
        "Agenda parcial" => "Partial calendar",
        "Aguarda " => "Waiting ",
        "Aguarda você" => "Needs you",
        "Aguardando amostras" => "Waiting for samples",
        "Aguardando sinal" => "Waiting for events",
        "Ajuste de mudo" => "Change mute state",
        "Ajuste de volume" => "Adjust volume",
        "Ajustes" => "Settings",
        "Ajustes da Ilha" => "Obsidiana settings",
        "Ajustes › Integrações" => "Settings › Integrations",
        "Alerta de temperatura" => "Heat alert",
        "Alguns itens incompatíveis" => "Some entries unsupported",
        "Alteração de rádio" => "Change radio state",
        "Alteração indisponível · botão direito para ver opções" => {
            "Unavailable · right-click for options"
        }
        "Alternar mudo" => "Toggle mute",
        "Alto-falantes" => "Speakers",
        "Ao conectar ou desconectar um dispositivo" => "When a device connects or disconnects",
        "Ao lado de CPU e GPU" => "Next to CPU and GPU",
        "Ao mudar o volume pelo teclado ou fone" => "On volume changes from keyboard or headset",
        "Apelidos" => "Nicknames",
        "Aplicativo" => "App",
        "Aplicativos" => "Apps",
        "Argumentos incompatíveis com o PresentMon do pacote" => {
            "Incompatible bundled PresentMon arguments"
        }
        "Arquivo local opcional" => "Optional local file",
        "Atalho da Ilha indisponível" => "Obsidiana shortcut unavailable",
        "Atalho indisponível" => "Shortcut unavailable",
        "Ativado" => "On",
        "Ativado · sem conexão" => "On · disconnected",
        "Ativar" => "Enable",
        "Ativas por eventos" => "On · event listener",
        "Ativas · pausas de 750–1250 ms" => "On · 750–1250 ms between checks",
        "Ative em /hooks" => "Enable in /hooks",
        "Atividade desativada" => "Activity off",
        "Atividade e pedidos de atenção" => "Activity and requests for attention",
        "Atividade, espera e tempo da tarefa" => "Activity, waiting and elapsed time",
        "Atividades" => "Activity",
        "Atualizar" => "Refresh",
        "Atualizar dispositivos" => "Refresh devices",
        "Atualizar limites do Codex" => "Refresh Codex limits",
        "Aumentar volume" => "Volume up",
        "Auto · não detectado" => "Auto · not detected",
        "Automático" => "Automatic",
        "Automático ou manual" => "Automatic or manual",
        "Aviso recente · clique para silenciar" => "Recent alert · click to mute",
        "Avisos" => "Alerts",
        "Avisos recentes" => "Recent alerts",
        "Azul glacial" => "Ice blue",
        "Baixado" => "Downloaded",
        "Baixando" => "Downloading",
        "Barras" => "Bars",
        "Baterias" => "Batteries",
        "Biblioteca do PresentMon instalada não carregou" => "Could not load PresentMon library",
        "Bloqueado" => "Blocked",
        "Bloqueado pelo Windows" => "Blocked by Windows",
        "Botão direito para ver opções" => "Right-click for options",
        "Brave, Chrome ou Edge" => "Brave, Chrome or Edge",
        "Buscando a previsão no Open-Meteo" => "Getting the Open-Meteo forecast",
        "Buscando…" => "Loading…",
        "CPU com vários grupos de processadores" => "Multiple CPU groups",
        "CPU do sistema · tempo ocupado entre amostras" => {
            "System CPU · busy time between samples"
        }
        "CPU e GPU com sensor disponível" => "CPU and GPU with available sensors",
        "Cabo local" => "Local Ethernet",
        "Calendário" => "Calendar",
        "Calendário e compromissos" => "Calendar and events",
        "Caminho de inicialização inválido." => "Invalid startup path.",
        "Caminho do SDK do PresentMon inválido" => "Invalid PresentMon SDK path",
        "Capa e som" => "Cover and audio",
        "Chuva" => "Rain",
        "Cidade" => "City",
        "Cidade inválida" => "Invalid city",
        "Cidade não encontrada" => "City not found",
        "Cidade selecionada" => "Selected city",
        "Clima" => "Weather",
        "Clima desativado" => "Weather off",
        "Codex aguarda você" => "Codex needs you",
        "Codex não detectado" => "Codex not detected",
        "Codex trabalhando" => "Codex working",
        "Colar cidade brasileira" => "Paste a Brazilian city",
        "Compromisso" => "Event",
        "Compromissos anteriores" => "Previous events",
        "Concentração" => "Focus",
        "Concentração encerrada" => "Focus session ended",
        "Concluída" => "Completed",
        "Conectado" => "Connected",
        "Conectado   ·   Sem nível informado" => "Connected   ·   Battery level unavailable",
        "Conectando ao Windows…" => "Connecting to Windows…",
        "Conectores e sensores" => "Connectors and sensors",
        "Conexão Bluetooth" => "Bluetooth connection",
        "Conexão não confirmada" => "Connection unconfirmed",
        "Configurar na Ilha" => "Configure in Obsidiana",
        "Configurar notificações" => "Notification settings",
        "Configurações de Bluetooth" => "Bluetooth settings",
        "Configurações de Wi-Fi" => "Wi-Fi settings",
        "Configurações de rede" => "Network settings",
        "Configurações de som" => "Sound settings",
        "Confira a cidade e a conexão. A Ilha tentará novamente." => {
            "Check the city and connection. We’ll try again."
        }
        "Confira o arquivo agenda.ics" => "Check agenda.ics",
        "Confira o login no Codex e clique em Atualizar." => {
            "Check your Codex login and click Refresh."
        }
        "Confira o nome antes de consultar a previsão" => {
            "Check the name before looking up the forecast"
        }
        "Conflito de sessão ETW do PresentMon" => "PresentMon ETW session conflict",
        "Consulta de quadros rejeitada pelo PresentMon" => "PresentMon rejected the frame query",
        "Consultando dispositivos…" => "Checking devices…",
        "Consultando sua conta do Codex…" => "Checking your Codex account…",
        "Consultando…" => "Checking…",
        "Contador" => "Timer",
        "Contagem concluída" => "Timer finished",
        "Contagem regressiva" => "Countdown",
        "Conteúdo e ordem das métricas" => "Metrics and their order",
        "Continuar" => "Resume",
        "Continuação" => "Continued",
        "Copie apenas o nome ou Cidade, UF" => "Copy just a name or City, State",
        "Copie o nome de uma cidade brasileira e cole na próxima tela." => {
            "Copy a Brazilian city name and paste it on the next screen."
        }
        "Copie uma cidade, por exemplo Curitiba, PR" => "Copy a city, for example Curitiba, PR",
        "Cor de destaque" => "Accent color",
        "Core Temp · núcleo mais quente" => "Core Temp · hottest core",
        "Cronômetro" => "Stopwatch",
        "Cápsula" => "Capsule",
        "Desativadas" => "Off",
        "Desativadas · ligue aqui para receber avisos" => "Off · enable here to receive alerts",
        "Desativado" => "Off",
        "Desativar" => "Disable",
        "Desativar clima e remover cidade" => "Turn off weather and remove city",
        "Desconectado" => "Disconnected",
        "Desempenho" => "Performance",
        "Detectado · configurar atividade" => "Detected · set up activity",
        "Dia todo" => "All day",
        "Diminuir volume" => "Volume down",
        "Dispositivo Bluetooth" => "Bluetooth device",
        "Dispositivo de áudio" => "Audio device",
        "Diário" => "Daily",
        "Download concluído" => "Download complete",
        "Download e upload   ·   Últimos 30 s" => "Download and upload   ·   Last 30 s",
        "Duração" => "Duration",
        "ETW negado. Use o serviço oficial do PresentMon" => {
            "ETW denied. Use the official PresentMon service"
        }
        "Econômico" => "Power saver",
        "Edição não abriu" => "Editor unavailable",
        "Em andamento" => "In progress",
        "Em pausa" => "Paused",
        "Em pausa · Avisos liberados" => "Paused · Alerts allowed",
        "Em repouso" => "Idle",
        "Encerrada" => "Stopped",
        "Encerrar" => "Quit",
        "Encerrar e zerar" => "Stop and reset",
        "Entrada" => "Input",
        "Entrada de áudio" => "Audio input",
        "Entrada indisponível ou de outra cópia" => "Entry unavailable or owned by another copy",
        "Enviar só esta cidade ao Open-Meteo" => "Send only this city to Open-Meteo",
        "Equilibrado" => "Balanced",
        "Escolha a aba" => "Choose a tab",
        "Escolha a métrica" => "Choose a metric",
        "Escolher aplicativos…" => "Choose apps…",
        "Escolher cidade" => "Choose city",
        "Escolher posições" => "Choose positions",
        "Escolher quais avisos aparecem na Ilha" => "Choose alerts to show on the island",
        "Espera" => "Waiting",
        "Exibir o conteúdo das mensagens na Ilha" => "Display message content on the island",
        "Explorador de Arquivos" => "File Explorer",
        "FPS requer API 3.3 ou mais recente da série 3 do PresentMon" => {
            "FPS requires PresentMon API 3.3 or newer in version 3"
        }
        "Faixa anterior" => "Previous track",
        "Falha ao configurar encerramento do PresentMon" => {
            "Could not configure PresentMon shutdown"
        }
        "Falha ao confirmar a inicialização." => "Could not verify startup.",
        "Falha ao salvar. Verifique o nome ou a pasta da Ilha" => {
            "Could not save. Check the name or app folder"
        }
        "Falha ao vincular o PresentMon à Ilha" => "Could not attach PresentMon to Obsidiana",
        "Fixado" => "Pinned",
        "Fixar" => "Pin",
        "Fixar métricas de desempenho" => "Pin performance metrics",
        "Fixação das métricas" => "Pin metrics",
        "Fluidez visual" => "Smooth motion",
        "Formato de quadros do SDK do PresentMon incompatível" => {
            "Incompatible PresentMon frame format"
        }
        "Garoa" => "Drizzle",
        "GetSystemTimes indisponível ou intervalo inválido" => {
            "GetSystemTimes unavailable or invalid interval"
        }
        "Gravação das preferências" => "Save preferences",
        "Hoje" => "Today",
        "Idioma" => "Language",
        "Indicador desativado" => "Indicator off",
        "Indisponível" => "Unavailable",
        "Iniciar" => "Start",
        "Iniciar com o Windows" => "Start with Windows",
        "Iniciar com o Windows indisponível" => "Start with Windows unavailable",
        "Iniciar cronômetro" => "Start stopwatch",
        "Instalado · requer sessão" => "Installed · session required",
        "Integrações" => "Integrations",
        "Início, avisos e indicadores" => "Startup, alerts and indicators",
        "Janela" => "Window",
        "Job Object indisponível" => "Job Object unavailable",
        "Já notificou · permitido por padrão" => "Previously received · allowed by default",
        "Lavanda" => "Lavender",
        "Leitura das preferências" => "Read preferences",
        "Leitura desatualizada" => "Outdated reading",
        "Leitura disponível" => "Data available",
        "Leitura indisponível" => "Data unavailable",
        "Limite de resposta excedido" => "Response too large",
        "Limites de uso" => "Usage limits",
        "Limites indisponíveis" => "Limits unavailable",
        "Limpar histórico da Ilha" => "Clear alert history",
        "Limpar indicador" => "Clear status",
        "Limpar indicador do Codex" => "Clear Codex status",
        "Limpo" => "Clear",
        "Lista indisponível" => "List unavailable",
        "Mantenha pelo menos uma métrica" => "Keep at least one metric",
        "Manter as métricas escolhidas na cápsula" => "Keep selected metrics on the capsule",
        "Memória física indisponível" => "Physical memory unavailable",
        "Mensagens e fim de atividades" => "Messages and completed activity",
        "Menta" => "Mint",
        "Menu da bandeja" => "Tray menu",
        "Microfone" => "Microphone",
        "Microfone em uso" => "Microphone in use",
        "Microfone silenciado" => "Microphone muted",
        "Mixer de áudio" => "Volume mixer",
        "Mixer do Windows" => "Windows mixer",
        "Modo jogo" => "Game mode",
        "Mostrar gráficos dos últimos 60 segundos" => "Show charts for the last 60 seconds",
        "Mostrar prévias" => "Show previews",
        "Mostrar prévias de mensagens" => "Show message previews",
        "Mostrar só recentes e configurados" => "Show recent and configured apps",
        "Mostrar todos os aplicativos" => "Show all apps",
        "Motor da GPU indisponível no PDH" => "GPU engine unavailable in PDH",
        "Mudo" => "Mute",
        "Mudo da saída" => "Mute output",
        "Mudo do microfone" => "Mute microphone",
        "Máx." => "High",
        "Mês anterior" => "Previous month",
        "Mídia" => "Media",
        "Mídia do Windows" => "Windows media",
        "Mín." => "Low",
        "Música" => "Music",
        "Na barra fixada" => "On the pinned bar",
        "Navegador" => "Browser",
        "Navegador e Steam" => "Browser and Steam",
        "Nenhum aplicativo gráfico em primeiro plano" => "No foreground graphics app",
        "Nenhum dispositivo disponível" => "No devices available",
        "Nenhum dispositivo pareado ou conectado" => "No paired or connected devices",
        "Nenhum quadro exibido recebido do PresentMon" => "No displayed frames from PresentMon",
        "Nenhuma mídia em reprodução" => "Nothing playing",
        "Nenhuma partida nesta sessão" => "No games this session",
        "Nenhuma sessão de áudio disponível" => "No audio sessions available",
        "Neve" => "Snow",
        "Nome na Ilha" => "Display name",
        "Nome na Ilha. Enter salva, Esc cancela" => "Display name. Enter saves, Escape cancels",
        "Notificações" => "Notifications",
        "Notificações (desativadas)" => "Notifications (off)",
        "Nova mensagem" => "New message",
        "Nova notificação" => "New notification",
        "Novo aviso" => "New alert",
        "Nublado" => "Cloudy",
        "Nuvens" => "Partly cloudy",
        "Não detectado" => "Not detected",
        "Não detectado · como obter" => "Not detected · how to install",
        "Não foi possível abrir o guia local. Confira a pasta de integrações." => {
            "Local guide unavailable. Check the integrations folder."
        }
        "Névoa" => "Fog",
        "Nível do microfone" => "Microphone level",
        "O Windows ainda não confirmou o dispositivo padrão de multimídia." => {
            "Windows has yet to confirm the default media device."
        }
        "O Windows não abriu a página de configurações." => "Windows could not open Settings.",
        "O Windows não confirmou a alteração" => "Windows did not confirm the change",
        "O Windows não expôs um rádio individual que possa ser alterado." => {
            "Windows did not provide an adjustable radio."
        }
        "O Windows não forneceu os dispositivos" => "Windows did not provide a device list",
        "O Windows recusou acesso ao rádio." => "Windows denied access to the radio.",
        "O dispositivo de áudio já não está disponível." => {
            "The audio device is no longer available."
        }
        "Observador de mídia" => "Media listener",
        "Observador de rede" => "Network listener",
        "Observador de rádios" => "Radio listener",
        "Obsidiana • clique direito para opções" => "Obsidiana • right-click for options",
        "Ocultar" => "Hide",
        "Ocultar as métricas quando a Ilha estiver recolhida" => "Hide metrics when collapsed",
        "Onda" => "Wave",
        "Opção da bandeja" => "Tray option",
        "Ordem das abas" => "Tab order",
        "Ordem das métricas" => "Metric order",
        "Outra cópia já está registrada." => "Another copy is already registered.",
        "Outra sessão de mídia ativa" => "Other media session active",
        "Padrão de multimídia" => "Default playback device",
        "Pancadas" => "Showers",
        "Para este dia" => "For this day",
        "Pareado" => "Paired",
        "Partida" => "Game",
        "Partidas" => "Games",
        "Pausadas · silêncio em tela cheia" => "Paused · silenced in full screen",
        "Pausar" => "Pause",
        "Periférico" => "Device",
        "Permitido na Ilha" => "Allowed on the island",
        "Permitido por padrão" => "Allowed by default",
        "Permitido · avisos gerais desligados" => "Allowed · notifications off",
        "Permitir novos aplicativos" => "Allow new apps",
        "Pontos" => "Dots",
        "Poucas nuvens" => "Mostly clear",
        "Prata" => "Silver",
        "Precisa da sua atenção" => "Needs your attention",
        "Preferências" => "Preferences",
        "Preferências e atividades" => "Preferences and activity",
        "Preferências excedem o limite de tamanho" => "Preferences exceed the size limit",
        "Preferências protegidas após falha de leitura" => {
            "Preferences protected after a read error"
        }
        "PresentMon 2.6.1 x64 ausente na pasta da Ilha" => {
            "PresentMon 2.6.1 x64 missing from app folder"
        }
        "PresentMon encerrou ou o aplicativo foi fechado" => "PresentMon or the app closed",
        "PresentMon retornou erro durante a coleta" => "PresentMon error during sampling",
        "Previsão" => "Forecast",
        "Previsão de 3 dias" => "3-day forecast",
        "Previsão e localização  ·  CC BY" => "Forecast and location  ·  CC BY",
        "Previsão indisponível" => "Forecast unavailable",
        "Previsão inválida" => "Invalid forecast",
        "Principal" => "Home",
        "Progresso do navegador e da Steam" => "Browser and Steam progress",
        "Próxima faixa" => "Next track",
        "Próximo mês" => "Next month",
        "Próximos compromissos" => "Next events",
        "Pêssego" => "Peach",
        "Quando a barra não estiver fixada" => "While unpinned",
        "Reações breves" => "Quick reactions",
        "Receber de novos aplicativos" => "Allow new apps",
        "Receber notificações do Windows" => "Receive Windows notifications",
        "Recolher ilha" => "Collapse Obsidiana",
        "Rede" => "Network",
        "Rede local" => "Local network",
        "Rede sem fio atual" => "Current wireless network",
        "Regra para apps sem escolha individual" => "Default for apps without a personal rule",
        "Relógio" => "Clock",
        "Relógio QPC indisponível" => "QPC clock unavailable",
        "Renomear" => "Rename",
        "Renomear periférico" => "Rename device",
        "Renovação não informada" => "Reset time unavailable",
        "Reproduza uma música ou vídeo para começar." => "Play a song or video to get started.",
        "Reproduzir" => "Play",
        "Responder" => "Reply",
        "Resposta inválida" => "Invalid response",
        "Restaurar a última fixação ao entrar" => "Restore the last pin setting at sign-in",
        "Restaurar abas" => "Reset tabs",
        "Restaurar métricas" => "Reset metrics",
        "Restaurar nome original" => "Restore original name",
        "Restaurar ordem original" => "Restore default order",
        "Rever última partida" => "Last game summary",
        "Revise /hooks no Codex" => "Review /hooks in Codex",
        "Rosa" => "Pink",
        "SDK do PresentMon incompatível" => "Incompatible PresentMon SDK",
        "Saldo de uso" => "Usage balance",
        "Saldo diário" => "Daily balance",
        "Saldo semanal" => "Weekly balance",
        "Salvar apelido" => "Save nickname",
        "Salvar aplicativos" => "Save apps",
        "Salvar nome" => "Save name",
        "Saída" => "Output",
        "Saída de áudio" => "Audio output",
        "Seleção de dispositivo" => "Select device",
        "Sem agenda vinculada" => "No linked calendar",
        "Sem atalho disponível" => "No shortcut available",
        "Sem baterias disponíveis" => "No batteries available",
        "Sem compromissos" => "No events",
        "Sem conexão" => "Offline",
        "Sem entrada" => "No input",
        "Sem foco para editar · tente novamente" => "No keyboard focus · try again",
        "Sem leitura · requisitos" => "No data · requirements",
        "Sem leitura · usar Core Temp" => "No data · use Core Temp",
        "Sem nível informado" => "Level unavailable",
        "Sem permissão do Windows" => "Windows permission denied",
        "Sem rede" => "Offline",
        "Sem saída" => "No output",
        "Sem sessão · como conectar" => "No session · how to connect",
        "Sem volume" => "No volume",
        "Semanal" => "Weekly",
        "Sempre mostrar" => "Always show",
        "Serviço do PresentMon interrompeu a leitura do processo" => {
            "PresentMon service stopped sampling the process"
        }
        "Serviço do PresentMon não respondeu" => "PresentMon service did not respond",
        "Serviço não conseguiu rastrear o processo" => "Service could not track the process",
        "Serviço oficial do PresentMon não encontrado" => "Official PresentMon service not found",
        "Sessão do Spotify selecionada" => "Spotify session selected",
        "Silenciado na Ilha" => "Muted on the island",
        "Silenciar avisos em tela cheia" => "Silence full-screen alerts",
        "Sinais desligados" => "Events off",
        "Sinais sem confirmação" => "Events unconfirmed",
        "Sinal recebido nesta sessão" => "Event received this session",
        "Sistema" => "System",
        "Solicitar acesso novamente" => "Request access again",
        "Sons do sistema" => "System sounds",
        "Spotify e mídia" => "Spotify and media",
        "Subtrair 1 minuto" => "Subtract 1 minute",
        "Subtrair 5 minutos" => "Subtract 5 minutes",
        "Só alertas térmicos" => "Temperature alerts only",
        "Só alertas térmicos na Ilha" => "Only temperature alerts on the island",
        "Tarefa concluída" => "Task completed",
        "Tarefa encerrada" => "Task stopped",
        "Tarefas do Codex" => "Codex tasks",
        "Temperatura alta" => "High temperature",
        "Temperatura da CPU" => "CPU temperature",
        "Temperatura inválida" => "Invalid temperature",
        "Temperaturas" => "Temperatures",
        "Tempo" => "Timers",
        "Tempo em foco, FPS e resumo ao sair" => "Time in focus, FPS and session summary",
        "Tempo esgotado" => "Time’s up",
        "Temporizador" => "Timer",
        "Testar WhatsApp" => "Test WhatsApp",
        "Testar aviso de música" => "Test music alert",
        "Testar aviso na Ilha" => "Test an alert",
        "Testar pedido de atenção" => "Test request for attention",
        "Testar tarefa concluída" => "Test completed task",
        "Teste de aviso" => "Test notification",
        "Tocar ou pausar" => "Play or pause",
        "Trabalhando" => "Working",
        "Trovoada" => "Thunderstorms",
        "Tráfego de rede" => "Network traffic",
        "Uso" => "Usage",
        "Uso da CPU · temperatura indisponível nesta sessão" => {
            "CPU usage · temperature unavailable this session"
        }
        "Uso de recursos" => "Resource usage",
        "VRAM dedicada indisponível no PDH/DXGI" => "Dedicated VRAM unavailable in PDH/DXGI",
        "Veja Ajustes › Integrações para instalar." => {
            "Open Settings › Integrations to install."
        }
        "Velocidade da rede" => "Network speed",
        "Verificando sinais…" => "Checking events…",
        "Visualizador de áudio" => "Audio visualizer",
        "Visível · última aba" => "Visible · last tab",
        "Voltar" => "Back",
        "Voltar ao Wi-Fi" => "Back to Wi-Fi",
        "Voltar ao clima" => "Back to Weather",
        "Voltar ao sistema" => "Back to System",
        "Voltar ao tempo" => "Back to Timers",
        "Voltar aos ajustes" => "Back to Settings",
        "Voltar aos medidores" => "Back to meters",
        "Voltar à Principal" => "Back to Home",
        "Voltar à ordem das abas" => "Back to tab order",
        "Voltar à ordem das métricas" => "Back to metric order",
        "Volume da saída" => "Output volume",
        "Volume da sessão de mídia" => "Media session volume",
        "Volume de saída" => "Output volume",
        "Wi-Fi local" => "Local Wi-Fi",
        "Windows recusou iniciar o PresentMon" => "Windows denied PresentMon startup",
        "Windows · inglês" => "Windows · English",
        "Windows · português" => "Windows · Portuguese",
        "abril" => "April",
        "agosto" => "August",
        "ativado" => "on",
        "bloqueado pelo Windows" => "blocked by Windows",
        "conectado" => "connected",
        "desativado" => "off",
        "desmarcado" => "unchecked",
        "dezembro" => "December",
        "dom" => "Sun",
        "domingo" => "Sunday",
        "estado indisponível" => "status unavailable",
        "fevereiro" => "February",
        "indisponível" => "unavailable",
        "janeiro" => "January",
        "julho" => "July",
        "junho" => "June",
        "maio" => "May",
        "marcado" => "checked",
        "março" => "March",
        "novembro" => "November",
        "outubro" => "October",
        "qua" => "Wed",
        "quarta-feira" => "Wednesday",
        "qui" => "Thu",
        "quinta-feira" => "Thursday",
        "seg" => "Mon",
        "segunda-feira" => "Monday",
        "sem leitura" => "no data",
        "setembro" => "September",
        "sex" => "Fri",
        "sexta-feira" => "Friday",
        "sáb" => "Sat",
        "sábado" => "Saturday",
        "ter" => "Tue",
        "terça-feira" => "Tuesday",
        "Últimos 60 s   ·   Lacunas indicam ausência de leitura" => {
            "Last 60 s   ·   Gaps indicate missing data"
        }
        "Sessão do Windows" => "Windows session",
        "Posição" => "Position",
        "Média" => "Avg",
        "A Ilha não pôde iniciar." => "Obsidiana could not start.",
        "Argumento desconhecido." => "Unknown argument.",
        "Inteligente" => "Smart",
        "Na Ilha" => "On the island",
        "Janela ativa" => "Active window",
        "Tela principal" => "Primary display",
        "Seguir janela ativa" => "Follow active window",
        "Todas as telas" => "All displays",
        "Ausente · usando a principal" => "Missing · using primary",
        "Tela fixa" => "Fixed display",
        "Exibição" => "Display",
        "Tela dos avisos" => "Alert display",
        "Versão" => "Version",
        "Plataforma" => "Platform",
        "Telas · escala" => "Displays · scale",
        "Perfil em uso" => "Active profile",
        "Revisar no GitHub" => "Review on GitHub",
        "Só o rascunho · pode ser público" => "Draft only · may be public",
        "Estável" => "Stable",
        "GitHub indisponível" => "GitHub unavailable",
        "Canal inacessível" => "Channel inaccessible",
        "Sem versão neste canal" => "No release on this channel",
        "Atualização manual" => "Manual update",
        "Ver versão no GitHub" => "View release on GitHub",
        "Cópia portátil ou não verificada" => "Portable or unverified copy",
        "Em dia neste canal" => "Up to date on this channel",
        "Nova versão" => "New version",
        "Não verificado" => "Unverified",
        "Baixando e verificando…" => "Downloading and verifying…",
        "Pronto para instalar" => "Ready to install",
        "Em uso" => "Installed",
        "Canal automático" => "Update channel",
        "Consultar agora" => "Check now",
        "Baixar e verificar" => "Download and verify",
        "Encerrar e instalar" => "Quit and install",
        "Instalação bloqueada" => "Installation blocked",
        "Assinatura ou dados inválidos" => "Signature or data check failed",
        "Ver versões" => "View releases",
        "Não foi possível abrir o navegador." => "Unable to open the browser.",
        "Baixar o instalador e verificar a assinatura? Você decidirá depois se quer instalar." => "Download the installer and verify its signature? You can decide whether to install it afterward.",
        "Abrir o instalador verificado e encerrar a Ilha? Os avisos da sessão serão perdidos." => "Open the verified installer and quit Obsidiana? Session alerts will be lost.",
        "Enviar estes dados ao GitHub para abrir um rascunho? Você decide se publica. Uma issue pode ficar pública." => "Send these details to GitHub to open a draft? You decide whether to publish. Issues can become public.",
        "Ajustes › Preferências › Atualizações" => "Settings › Preferences › Updates",
        "Atualizações" => "Updates",
        "Diagnóstico" => "Diagnostics",
        "Revisar dados locais" => "Review local details",
        "Voltar às preferências" => "Back to preferences",
        "Ainda sem consulta" => "No checks yet",
        "Preferências protegidas" => "Read-only preferences",
        _ => source,
    }
}

// Both formats are checked by rustc. Callers pass dynamic values explicitly.
#[cfg(windows)]
macro_rules! tr_format {
    ("   ·   {level}% de bateria" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("   ·   {level}% battery" $(, $($args)*)?) } else { format!("   ·   {level}% de bateria" $(, $($args)*)?) } };
    (", mais {}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!(", plus {}" $(, $($args)*)?) } else { format!(", mais {}" $(, $($args)*)?) } };
    (", {} com {}% restantes, {}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!(", {} with {}% left, {}" $(, $($args)*)?) } else { format!(", {} com {}% restantes, {}" $(, $($args)*)?) } };
    ("Aba {}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{} tab" $(, $($args)*)?) } else { format!("Aba {}" $(, $($args)*)?) } };
    ("Avisos, {}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Alerts, {}" $(, $($args)*)?) } else { format!("Avisos, {}" $(, $($args)*)?) } };
    ("Bateria baixa   ·   {percent}%" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Low battery   ·   {percent}%" $(, $($args)*)?) } else { format!("Bateria baixa   ·   {percent}%" $(, $($args)*)?) } };
    ("Concentração, silenciar avisos, {} min" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Focus, mute alerts, {} min" $(, $($args)*)?) } else { format!("Concentração, silenciar avisos, {} min" $(, $($args)*)?) } };
    ("Conectado   ·   {n}% de bateria" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Connected   ·   {n}% battery" $(, $($args)*)?) } else { format!("Conectado   ·   {n}% de bateria" $(, $($args)*)?) } };
    ("Entrada, {}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Input, {}" $(, $($args)*)?) } else { format!("Entrada, {}" $(, $($args)*)?) } };
    ("FPS exibido · PresentMon · {name}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Presented FPS · PresentMon · {name}" $(, $($args)*)?) } else { format!("FPS exibido · PresentMon · {name}" $(, $($args)*)?) } };
    ("Iniciar, {} min, {}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Start, {} min, {}" $(, $($args)*)?) } else { format!("Iniciar, {} min, {}" $(, $($args)*)?) } };
    ("Mín. {}   ·   Máx. {}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Low {}   ·   High {}" $(, $($args)*)?) } else { format!("Mín. {}   ·   Máx. {}" $(, $($args)*)?) } };
    ("Renova em {:02}/{:02} às {:02}:{:02}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Resets {1:02}/{0:02} at {2:02}:{3:02}" $(, $($args)*)?) } else { format!("Renova em {:02}/{:02} às {:02}:{:02}" $(, $($args)*)?) } };
    ("Rolagem de {}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Scroll {}" $(, $($args)*)?) } else { format!("Rolagem de {}" $(, $($args)*)?) } };
    ("Saldo · {}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Balance · {}" $(, $($args)*)?) } else { format!("Saldo · {}" $(, $($args)*)?) } };
    ("Saída, {}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Output, {}" $(, $($args)*)?) } else { format!("Saída, {}" $(, $($args)*)?) } };
    ("Temporizador, ajustar duração, {} min" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Timer, set duration, {} min" $(, $($args)*)?) } else { format!("Temporizador, ajustar duração, {} min" $(, $($args)*)?) } };
    ("Usar {city}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Use {city}" $(, $($args)*)?) } else { format!("Usar {city}" $(, $($args)*)?) } };
    ("Use Ctrl + Alt + {}. Você pode trocar o atalho pela bandeja." $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("Use Ctrl + Alt + {}. You can change the shortcut in the tray." $(, $($args)*)?) } else { format!("Use Ctrl + Alt + {}. Você pode trocar o atalho pela bandeja." $(, $($args)*)?) } };
    ("{adapter} · motor mais ocupado" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{adapter} · busiest engine" $(, $($args)*)?) } else { format!("{adapter} · motor mais ocupado" $(, $($args)*)?) } };
    ("{count} novas mensagens" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{count} new messages" $(, $($args)*)?) } else { format!("{count} novas mensagens" $(, $($args)*)?) } };
    ("{count} novas notificações" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{count} new notifications" $(, $($args)*)?) } else { format!("{count} novas notificações" $(, $($args)*)?) } };
    ("{count} pedidos de atenção" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{count} requests for attention" $(, $($args)*)?) } else { format!("{count} pedidos de atenção" $(, $($args)*)?) } };
    ("{count} tarefas concluídas" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{count} completed tasks" $(, $($args)*)?) } else { format!("{count} tarefas concluídas" $(, $($args)*)?) } };
    ("{id} de {month} de {}{state}{has_events}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{month} {id}, {}{state}{has_events}" $(, $($args)*)?) } else { format!("{id} de {month} de {}{state}{has_events}" $(, $($args)*)?) } };
    ("{name} · indisponível" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{name} · unavailable" $(, $($args)*)?) } else { format!("{name} · indisponível" $(, $($args)*)?) } };
    ("{n}% de bateria" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{n}% battery" $(, $($args)*)?) } else { format!("{n}% de bateria" $(, $($args)*)?) } };
    ("{used} MB · capacidade indisponível" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{used} MB · capacity unavailable" $(, $($args)*)?) } else { format!("{used} MB · capacidade indisponível" $(, $($args)*)?) } };
    ("{used} de {capacity} MB" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{used} of {capacity} MB" $(, $($args)*)?) } else { format!("{used} de {capacity} MB" $(, $($args)*)?) } };
    ("{used} de {capacity} MB · {percentage}%" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{used} of {capacity} MB · {percentage}%" $(, $($args)*)?) } else { format!("{used} de {capacity} MB · {percentage}%" $(, $($args)*)?) } };
    ("{} de {}" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{} {}" $(, $($args)*)?) } else { format!("{} de {}" $(, $($args)*)?) } };
    ("{} dias" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{} days" $(, $($args)*)?) } else { format!("{} dias" $(, $($args)*)?) } };
    ("{} · Nenhum aviso recente" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{} · No recent alerts" $(, $($args)*)?) } else { format!("{} · Nenhum aviso recente" $(, $($args)*)?) } };
    ("{}, duração atual {} min" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{}, current duration {} min" $(, $($args)*)?) } else { format!("{}, duração atual {} min" $(, $($args)*)?) } };
    ("{}, {}, renomear" $(, $($args:tt)*)?) => { if $crate::i18n::english() { format!("{}, {}, rename" $(, $($args)*)?) } else { format!("{}, {}, renomear" $(, $($args)*)?) } };
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn ui_language_uses_windows_unless_overridden() {
        for language in [0x416, 0x816] {
            assert!(!Language::Windows.resolve(language));
            assert!(Language::English.resolve(language));
        }
        for language in [0x409, 0x809, 0x407] {
            assert!(Language::Windows.resolve(language));
            assert!(!Language::Portuguese.resolve(language));
        }
        for (key, expected) in [
            ("Clima", "Weather"),
            ("dezembro", "December"),
            ("Volume da saída", "Output volume"),
            ("Codex", "Codex"),
        ] {
            assert_eq!(translate(key), expected);
        }
    }
}
