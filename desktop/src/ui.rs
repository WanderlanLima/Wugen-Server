//! The window: the server and its rules.

use crate::data::{Info, Problem, ServerData};
use crate::host::{Phase, Programs, Session, Shared, Status};
use crate::net::{self, Door};
use crate::rules::{Balance, LIFE, LIMITS, LimitSet, Mode, RULES, Rules};
use crate::settings::{COLORS, Reach, Settings, known_color};
use crate::strike::{self, Paint, card, choices, mark, note, slab, slab_sized, title};
use crate::text::{t, tf};
use crate::update::{State, Updater};
use eframe::egui::{self, RichText, ScrollArea, TextEdit, Ui, vec2};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{Receiver, channel};

/// How a backup, restore or deletion ended.
enum Finished {
    Nothing,
    BackedUp,
    Staged(Info),
    Restored(Info),
    Deleted,
    /// A player's new password.
    Password { name: String, temp: Option<String> },
    /// A player's picture is off its card (`None`: no such player).
    Picture { name: String, had: Option<bool> },
    Failed(Problem),
}

/// The program to open when this one ends, and whether it hosts at once.
pub type Next = Arc<Mutex<Option<(PathBuf, bool)>>>;

/// How long the window says that it opens again.
const NOTICE: f64 = 4.0;

enum Dialog {
    Say { title: String, text: String },
    Restore(Info),
    Delete { typed: String },
    /// Whose password to replace, then the new one.
    Whose { typed: String },
    /// Whose card loses its picture.
    Picture { typed: String },
    Password { name: String, temp: String },
    Close,
    Update(String),
}

pub struct App {
    set: Settings,
    rules: Rules,
    port: String,
    file: PathBuf,
    data_dir: PathBuf,
    programs: Programs,
    shared: Arc<Shared>,
    session: Option<Session>,
    on_rules: bool,
    dialog: Option<Dialog>,
    task: Option<Receiver<Finished>>,
    /// The button that copied last, and until when it says so.
    copied: Option<(&'static str, f64)>,
    closing: bool,
    updater: Option<Updater>,
    next: Next,
    /// The server stops for an update and comes back after it.
    again: bool,
    /// When the notice of the update began.
    notice: Option<f64>,
}

fn reach_name(r: Reach) -> &'static str {
    match r {
        Reach::Tunnel => "Túnel",
        Reach::Direct => "Direto",
        Reach::Public => "Para todos",
        Reach::Lan => "Mesma rede",
    }
}

fn reach_note(r: Reach) -> &'static str {
    match r {
        Reach::Tunnel => {
            "Amigos entram de qualquer lugar, sem mexer no roteador, e o seu IP não aparece. O caminho passa pela Cloudflare, então o atraso pode ser maior."
        }
        Reach::Direct => {
            "Amigos entram de qualquer lugar direto neste computador, com menos atraso. Precisa de uma porta aberta no roteador; o programa tenta abrir sozinho."
        }
        Reach::Public => {
            "Todos que têm o jogo veem este servidor na lista e entram com um toque, sem túnel e sem prazo. Precisa de uma porta aberta no roteador; o programa tenta abrir sozinho."
        }
        Reach::Lan => {
            "Só entra quem está no mesmo Wi-Fi ou cabo. É o de menor atraso e não usa a internet."
        }
    }
}

const DIRECT_WARNING: &str = "Sem o túnel, os jogadores veem o seu IP e a conexão não é criptografada. Convide só quem você conhece, e use no servidor uma senha que não usa em outro lugar.";

const PUBLIC_WARNING: &str = "O seu IP não aparece no programa nem no jogo. Mas a conexão vem direto para cá e não é criptografada: quem entende de redes consegue descobrir o IP. Para escondê-lo de verdade, use o Túnel.";

const SHARED_IP: &str = "O seu roteador não tem um IP só dele na internet, provavelmente porque a operadora divide um entre vários clientes. Assim ninguém consegue entrar direto: use o Túnel, ou peça um IP público à operadora.";

/// `dd/mm/aaaa` of a time in milliseconds, as (day, month, year).
fn date(ms: u64) -> (u64, u64, u64) {
    // days to a date (Howard Hinnant's algorithm)
    let z = ms / 86_400_000 + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (doy - (153 * mp + 2) / 5 + 1, month, yoe + era * 400 + u64::from(month <= 2))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// What to send a friend.
fn invite(reach: Reach, url: &str) -> String {
    if reach == Reach::Tunnel {
        return tf("share_text", &[url]);
    }
    format!(
        "Entre no meu servidor de Wugen.\nNo jogo, abra ONLINE, toque em + NOVO SERVIDOR e cole este endereço:\n{url}"
    )
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, home: &Path, next: Next, host: bool) -> App {
        strike::setup(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let file = home.join("settings.properties");
        let set = Settings::load(&file);
        let shared = Shared::new(move || ctx.request_repaint());
        let mut app = App {
            updater: Updater::start(&shared),
            next,
            again: false,
            notice: None,
            rules: Rules::read(&set.rules),
            port: set.port.to_string(),
            set,
            file,
            data_dir: home.join("rugen"),
            programs: Programs::find(),
            shared,
            session: None,
            on_rules: false,
            dialog: None,
            task: None,
            copied: None,
            closing: false,
        };
        if let Err(e) = app.data().recover() {
            app.say(t("data_failed"), &e.to_string());
        } else if host {
            app.start();
        }
        app
    }

    fn data(&self) -> ServerData {
        ServerData::new(&self.programs.server, &self.data_dir)
    }

    fn say(&mut self, title: &str, text: &str) {
        self.dialog = Some(Dialog::Say { title: title.into(), text: text.into() });
    }

    fn save(&mut self) {
        self.set.rules = self.rules.write();
        if let Err(e) = self.set.save(&self.file) {
            self.shared.log(format!("settings: {e}"));
        }
    }

    fn start(&mut self) {
        if self.set.reach != Reach::Tunnel {
            match self.port.trim().parse::<u16>() {
                Ok(p) if p >= 1024 => self.set.port = p,
                _ => return self.say("Porta inválida", "Use um número de 1024 a 65535. O comum é 7777."),
            }
            let typed = self.set.address.trim();
            if self.set.reach == Reach::Direct
                && !typed.is_empty()
                && net::typed_address(typed, self.set.port).is_none()
            {
                return self.say(
                    "Endereço inválido",
                    "Digite só o IP ou o nome, como 177.10.20.30 ou minhacasa.ddns.net. Se deixar vazio, o programa pergunta ao roteador.",
                );
            }
        }
        self.set.name = self.set.name.trim().to_string();
        if self.set.name.is_empty() {
            self.set.name = t("default_name").into();
        }
        self.set.motd = self.set.motd.trim().to_string();
        self.save();
        if let Err(e) = std::fs::create_dir_all(&self.data_dir) {
            return self.say(t("data_failed"), &e.to_string());
        }
        self.session = Some(Session::start(
            self.programs.clone(),
            self.data_dir.clone(),
            self.set.clone(),
            self.rules.names(),
            Arc::clone(&self.shared),
        ));
    }

    /// Runs `work` beside the window.
    fn run(&mut self, work: impl FnOnce(ServerData) -> Result<Finished, Problem> + Send + 'static) {
        let (tx, rx) = channel();
        let (data, shared) = (self.data(), Arc::clone(&self.shared));
        std::thread::spawn(move || {
            let done = work(data).unwrap_or_else(|p| {
                shared.log(format!("data: {p:?}"));
                Finished::Failed(p)
            });
            let _ = tx.send(done);
            shared.wake();
        });
        self.task = Some(rx);
    }

    fn backup(&mut self) {
        if !self.data().exists() {
            return self.say(t("data_failed"), t("problem_empty"));
        }
        let info = Info {
            name: self.set.name.clone(),
            motd: self.set.motd.clone(),
            color: Some(self.set.color.clone()),
            rules: Some(self.rules.write()),
            created_ms: now_ms(),
        };
        self.run(move |data| {
            let (d, m, y) = date(info.created_ms);
            let to = rfd::FileDialog::new()
                .set_title(t("backup"))
                .add_filter("Backup do Wugen Server", &["zip"])
                .set_file_name(format!("wugen-server-{y}-{m:02}-{d:02}.zip"))
                .save_file();
            let Some(mut to) = to else { return Ok(Finished::Nothing) };
            if to.extension().is_none() {
                to.set_extension("zip");
            }
            data.backup(&info, &to)?;
            Ok(Finished::BackedUp)
        });
    }

    fn restore(&mut self) {
        self.run(|data| {
            let from = rfd::FileDialog::new()
                .set_title(t("restore"))
                .add_filter("Backup do Wugen Server", &["zip"])
                .pick_file();
            match from {
                Some(from) => data.stage(&from).map(Finished::Staged),
                None => Ok(Finished::Nothing),
            }
        });
    }

    fn poll(&mut self) {
        let done = match self.task.as_ref().map(Receiver::try_recv) {
            Some(Ok(done)) => done,
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                Finished::Failed(Problem::Other("panic".into()))
            }
            _ => return,
        };
        self.task = None;
        match done {
            Finished::Nothing => {}
            Finished::BackedUp => self.say(t("backup_done"), t("backup_done_body")),
            Finished::Staged(info) => self.dialog = Some(Dialog::Restore(info)),
            Finished::Restored(info) => {
                self.set.name = info.name;
                self.set.motd = info.motd;
                if let Some(c) = info.color {
                    self.set.color = known_color(&c).into();
                }
                if let Some(r) = info.rules {
                    self.rules = Rules::read(&r);
                }
                self.save();
                self.say(t("restore_done"), t("restore_done_body"));
            }
            Finished::Password { name, temp: Some(temp) } => self.dialog = Some(Dialog::Password { name, temp }),
            Finished::Password { name, temp: None } => {
                self.say("Conta não encontrada", &format!("Ninguém se chama {name} neste servidor. Confira o nome com o jogador."));
            }
            Finished::Picture { name, had } => {
                let (title, text) = match had {
                    Some(true) => ("Imagem removida", format!("O cartão de {name} voltou a mostrar o lutador.")),
                    Some(false) => ("Sem imagem", format!("O cartão de {name} não tem imagem.")),
                    None => (
                        "Conta não encontrada",
                        format!("Ninguém se chama {name} neste servidor. O nome aparece no cartão e no ranking."),
                    ),
                };
                self.say(title, &text);
            }
            Finished::Deleted => self.say(t("delete_done"), t("delete_done_body")),
            Finished::Failed(p) => {
                let text = t(p.text()).replace("celular", "computador").replace("o app", "o programa");
                self.say(t("data_failed"), &text);
            }
        }
    }

    fn copy(&mut self, ui: &Ui, button: &'static str, text: String) {
        ui.ctx().copy_text(text);
        self.copied = Some((button, ui.input(|i| i.time) + 2.0));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(2100));
    }

    fn copy_button(&mut self, ui: &mut Ui, id: &'static str, name: &str, size: egui::Vec2, text: impl FnOnce() -> String) {
        let now = ui.input(|i| i.time);
        let said = self.copied.is_some_and(|(b, until)| b == id && now < until);
        let name = if said { t("copied") } else { name };
        if slab_sized(ui, name, Paint::Slate, size, true).clicked() {
            self.copy(ui, id, text());
        }
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Wugen").font(title(40.0)));
            ui.add_space(-2.0);
            ui.vertical(|ui| {
                ui.add_space(18.0);
                ui.label(RichText::new("SERVER").font(title(17.0)).color(strike::CARMINE));
            });
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(21.0);
                note(ui, env!("CARGO_PKG_VERSION"));
            });
        });
    }

    /// What there is to say about a newer version.
    fn update_card(&mut self, ui: &mut Ui, status: &Status) {
        let state = self.updater.as_ref().map(Updater::state).unwrap_or_default();
        match state {
            State::Current => return,
            State::Fetching(v, pct) => note(ui, &format!("Baixando a versão {v}: {pct}%")),
            State::Stuck(v, why) => card(ui, &format!("Saiu a versão {v}"), |ui| {
                note(ui, &why);
                let size = vec2(ui.available_width(), 42.0);
                self.copy_button(ui, "update", "Copiar link para baixar", size, Updater::link);
            }),
            State::Ready(v) if self.again || status.idle() => {
                ui.label(RichText::new(format!("Atualizando para a versão {v}. A janela já volta.")).color(strike::GOOD));
            }
            State::Ready(v) => card(ui, &format!("Versão {v} pronta"), |ui| {
                note(ui, "Ela entra sozinha quando o servidor parar.");
                let can = matches!(status.phase, Phase::Online | Phase::Reconnecting) && self.dialog.is_none();
                if slab(ui, "Atualizar agora", Paint::Slate, 42.0, can).clicked() {
                    self.dialog = Some(Dialog::Update(v.clone()));
                }
            }),
        }
        ui.add_space(6.0);
    }

    /// Puts a version that is ready in place while nothing goes on here: no
    /// server, no question, nobody typing.
    fn update(&mut self, ctx: &egui::Context, status: &Status) {
        let ready = matches!(self.updater.as_ref().map(Updater::state), Some(State::Ready(_)));
        let quiet = status.phase == Phase::Stopped || (self.again && status.idle());
        let busy = self.task.is_some() || self.dialog.is_some() || self.on_rules || self.closing;
        if !ready || !quiet || busy || ctx.egui_wants_keyboard_input() {
            self.notice = None;
            return;
        }
        let now = ctx.input(|i| i.time);
        let since = *self.notice.get_or_insert(now);
        if now - since < NOTICE && !self.again {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            return;
        }
        self.save();
        let host = std::mem::take(&mut self.again);
        match self.updater.as_ref().map(Updater::install) {
            Some(Ok(exe)) => {
                if let Ok(mut n) = self.next.lock() {
                    *n = Some((exe, host));
                }
                self.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some(Err(e)) => {
                self.shared.log(format!("update: {e}"));
                if host {
                    self.start();
                }
            }
            None => {}
        }
    }

    fn main(&mut self, ui: &mut Ui, status: &Status) {
        self.header(ui);
        ui.add_space(6.0);
        let room = ui.available_width();
        let left = (room * 0.52).floor();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            ui.vertical(|ui| {
                ui.set_width(left - 14.0);
                ui.spacing_mut().item_spacing.x = 10.0;
                self.server_card(ui, status);
                ui.add_space(6.0);
                self.rules_card(ui, status);
            });
            ui.vertical(|ui| {
                ui.set_width(room - left);
                ui.spacing_mut().item_spacing.x = 10.0;
                self.update_card(ui, status);
                self.status_card(ui, status);
                ui.add_space(6.0);
                self.data_card(ui, status);
            });
        });
    }

    fn field(ui: &mut Ui, label: &str, text: &mut String, hint: &str, max: usize, on: bool) -> bool {
        let id = ui.label(RichText::new(label).size(15.0).color(strike::SOFT)).id;
        let edit = TextEdit::singleline(text)
            .hint_text(hint)
            .char_limit(max)
            .margin(vec2(10.0, 8.0))
            .desired_width(f32::INFINITY);
        ui.add_enabled(on, edit).labelled_by(id).lost_focus()
    }

    fn server_card(&mut self, ui: &mut Ui, status: &Status) {
        let idle = status.idle();
        card(ui, t("look_title"), |ui| {
            let mut left = Self::field(ui, t("label_name"), &mut self.set.name, t("default_name"), 40, idle);
            left |= Self::field(ui, t("label_motd"), &mut self.set.motd, "", 120, idle);
            let chosen = COLORS.iter().position(|c| c.0 == self.set.color).unwrap_or(0);
            let name = t(&format!("color_{}", COLORS[chosen].0));
            ui.label(RichText::new(tf("label_color", &[name])).size(15.0).color(strike::SOFT));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let size = vec2((ui.available_width() - 14.0) / 8.0, 34.0);
                for (i, (id, rgb)) in COLORS.iter().enumerate() {
                    let name = t(&format!("color_{id}"));
                    if strike::swatch(ui, strike::color(*rgb), i == chosen, name, size, idle) {
                        self.set.color = id.to_string();
                        left = true;
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new("Como os jogadores entram").size(15.0).color(strike::SOFT));
            let at = Reach::ALL.iter().position(|r| *r == self.set.reach).unwrap_or(0);
            if let Some(i) = choices(ui, &Reach::ALL.map(reach_name), at, idle) {
                self.set.reach = Reach::ALL[i];
                left = true;
            }
            note(ui, reach_note(self.set.reach));
            if self.set.reach != Reach::Tunnel {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(90.0);
                        Self::field(ui, "Porta", &mut self.port, "7777", 5, idle);
                    });
                    if self.set.reach == Reach::Direct {
                        ui.vertical(|ui| {
                            let hint = "vazio: perguntar ao roteador";
                            left |= Self::field(ui, "Seu IP ou nome na internet", &mut self.set.address, hint, 253, idle);
                        });
                    }
                });
            }
            if self.set.reach == Reach::Direct {
                ui.label(RichText::new(DIRECT_WARNING).size(15.0).color(strike::WAIT));
            } else if self.set.reach == Reach::Public {
                ui.label(RichText::new(PUBLIC_WARNING).size(15.0).color(strike::WAIT));
            }
            if left && idle {
                self.save();
            }
        });
    }

    fn rules_card(&mut self, ui: &mut Ui, status: &Status) {
        card(ui, t("rules_title"), |ui| {
            ui.label(self.rules.title());
            if slab(ui, t("rules_change"), Paint::Slate, 42.0, status.idle()).clicked() {
                self.on_rules = true;
            }
            if !status.idle() {
                note(ui, "Para mudar, pare o servidor.");
            }
        });
    }

    fn status_card(&mut self, ui: &mut Ui, status: &Status) {
        let (color, text) = match status.phase {
            Phase::Stopped => (strike::IDLE, t("status_stopped").to_string()),
            Phase::Starting => (strike::WAIT, t("status_starting").into()),
            Phase::Connecting if matches!(self.set.reach, Reach::Direct | Reach::Public) => {
                (strike::WAIT, "Falando com o roteador…".into())
            }
            Phase::Connecting => (strike::WAIT, t("status_connecting").into()),
            Phase::Online => (strike::GOOD, t("status_online").into()),
            Phase::Reconnecting => (strike::WAIT, t("status_reconnecting").into()),
            Phase::Stopping => (strike::WAIT, t("stopping").into()),
            Phase::Failed => (strike::CARMINE, tf("status_failed", &[&status.error])),
        };
        card(ui, "Servidor", |ui| {
            ui.label(RichText::new(text).font(title(22.0)).color(color));
            let on = matches!(status.phase, Phase::Online | Phase::Reconnecting);
            if on {
                self.address(ui, status);
                ui.columns(3, |c| {
                    let n = status.counts;
                    let all = [(n.online, "count_online"), (n.rooms, "count_rooms"), (n.matches, "count_matches")];
                    for (ui, (n, name)) in c.iter_mut().zip(all) {
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(n.to_string()).font(title(26.0)));
                            note(ui, t(name));
                        });
                    }
                });
            }
            ui.add_space(4.0);
            if status.idle() {
                let ready = self.task.is_none() && self.dialog.is_none();
                if slab(ui, t("start"), Paint::Primary, 54.0, ready).clicked() {
                    self.start();
                }
            } else {
                let can = status.phase != Phase::Stopping;
                if slab(ui, t("stop"), Paint::Danger, 54.0, can).clicked()
                    && let Some(s) = &self.session
                {
                    s.request_stop();
                }
                note(ui, "Deixe esta janela aberta: fechar encerra o servidor.");
            }
        });
    }

    fn address(&mut self, ui: &mut Ui, status: &Status) {
        let port = self.set.port;
        if let Some(url) = status.url.clone() {
            note(ui, t("address"));
            ui.add(egui::Label::new(RichText::new(&url).size(18.0)).wrap());
            let reach = self.set.reach;
            ui.horizontal(|ui| {
                let size = vec2((ui.available_width() - 10.0) / 2.0, 42.0);
                self.copy_button(ui, "url", t("copy"), size, || url.clone());
                self.copy_button(ui, "invite", "Copiar convite", size, || invite(reach, &url));
            });
            if reach == Reach::Tunnel {
                note(ui, t("address_note"));
            }
        }
        if self.set.reach == Reach::Public {
            self.listed(ui, status);
        }
        let typed = !self.set.address.trim().is_empty();
        let told = match &status.door {
            Some(Door::Open(_)) => Some((strike::GOOD, format!("O roteador abriu a porta {port}."))),
            Some(Door::Shared) => Some((
                strike::WAIT,
                SHARED_IP.to_string(),
            )),
            Some(Door::Closed(_)) => Some((
                strike::WAIT,
                format!(
                    "O roteador não abriu a porta sozinho. Abra a porta {port} (TCP e UDP) nele, apontando para este computador{}. Se não der, use o Túnel.",
                    if typed || self.set.reach == Reach::Public { "" } else { ", e digite o seu IP da internet antes de iniciar" }
                ),
            )),
            None => None,
        };
        if let Some((color, text)) = told {
            ui.label(RichText::new(text).size(15.0).color(color));
        }
        if let Some(lan) = &status.lan {
            note(ui, "Para quem está na mesma rede");
            let lan = lan.clone();
            ui.horizontal(|ui| {
                ui.label(&lan);
                self.copy_button(ui, "lan", "Copiar", vec2(100.0, 30.0), || lan.clone());
            });
        }
        if self.set.reach != Reach::Tunnel {
            note(ui, "Se o firewall do computador perguntar, permita o rugen-server.");
        }
    }

    /// Whether the games find this server, and the code that puts it in
    /// their list.
    fn listed(&mut self, ui: &mut Ui, status: &Status) {
        let (color, text) = match (status.listed, &status.door) {
            (Some(true), _) => (strike::GOOD, "Os jogos já conseguem achar este servidor."),
            (Some(false), _) => (strike::WAIT, "Não consegui avisar os jogos. Tentando de novo em um minuto."),
            // said below
            (None, Some(Door::Shared)) => (strike::WAIT, ""),
            (None, _) => (strike::WAIT, "Avisando os jogos onde o servidor está…"),
        };
        if !text.is_empty() {
            ui.label(RichText::new(text).size(15.0).color(color));
        }
        if let Some(key) = status.key.clone() {
            let size = vec2(ui.available_width(), 42.0);
            self.copy_button(ui, "key", "Copiar código do servidor", size, || key);
            note(ui, "Mande este código ao dono do Wugen uma vez só: com ele, o servidor entra na lista de todos os jogadores. O código não mostra o seu IP.");
        }
    }

    fn data_card(&mut self, ui: &mut Ui, status: &Status) {
        card(ui, t("data_title"), |ui| {
            note(
                ui,
                "Contas, ranking e histórico ficam só neste computador. O backup também serve para levar o servidor do celular para cá, ou daqui para o celular.",
            );
            let free = self.task.is_none();
            let still = free && status.idle();
            ui.horizontal(|ui| {
                let size = vec2((ui.available_width() - 10.0) / 2.0, 42.0);
                if slab_sized(ui, t("backup"), Paint::Slate, size, free).clicked() {
                    self.backup();
                }
                if slab_sized(ui, t("restore"), Paint::Slate, size, still).clicked() {
                    self.restore();
                }
            });
            ui.horizontal(|ui| {
                let size = vec2((ui.available_width() - 10.0) / 2.0, 42.0);
                let shared = Arc::clone(&self.shared);
                self.copy_button(ui, "log", t("copy_log"), size, || shared.log_text());
                if slab_sized(ui, t("delete"), Paint::Danger, size, still).clicked() {
                    self.dialog = Some(Dialog::Delete { typed: String::new() });
                }
            });
            let size = vec2(ui.available_width(), 42.0);
            let known = free && self.dialog.is_none() && self.data().exists();
            if slab_sized(ui, "Nova senha para um jogador", Paint::Slate, size, known).clicked() {
                self.dialog = Some(Dialog::Whose { typed: String::new() });
            }
            if slab_sized(ui, "Remover a imagem de um jogador", Paint::Slate, size, known).clicked() {
                self.dialog = Some(Dialog::Picture { typed: String::new() });
            }
            if !free {
                note(ui, t("data_busy"));
            } else if !still {
                note(ui, t("data_stop"));
            }
        });
    }

    fn rules_screen(&mut self, ui: &mut Ui) {
        let before = self.rules.clone();
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("rules_title")).font(title(34.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if slab_sized(ui, t("rules_done"), Paint::Primary, vec2(170.0, 46.0), true).clicked() {
                    self.on_rules = false;
                }
            });
        });
        note(ui, t("rules_intro"));
        ui.add_space(4.0);
        let r = &mut self.rules;
        card(ui, t("ranked_life"), |ui| {
            ui.horizontal(|ui| {
                let size = vec2(56.0, 34.0);
                let less = slab_sized(ui, "-", Paint::Slate, size, r.ranked_life > LIFE.min);
                ui.allocate_ui(vec2(110.0, 34.0), |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new(r.ranked_life.to_string()).font(title(18.0)));
                    });
                });
                let more = slab_sized(ui, "+", Paint::Slate, size, r.ranked_life < LIFE.max);
                let by = i32::from(more.clicked()) - i32::from(less.clicked());
                r.ranked_life = (r.ranked_life + by * LIFE.step).clamp(LIFE.min, LIFE.max);
            });
            note(ui, t("ranked_life_note"));
        });
        ui.add_space(6.0);
        card(ui, t("balance_title"), |ui| {
            let names = Balance::ALL.map(|b| t(&format!("balance_{}", b.id())));
            let at = Balance::ALL.iter().position(|b| *b == r.balance).unwrap_or(0);
            if let Some(i) = choices(ui, &names, at, true) {
                r.balance = Balance::ALL[i];
            }
            note(ui, t(&format!("balance_{}_note", r.balance.id())));
            if mark(ui, r.any_fighter, t("any_fighter")) {
                r.any_fighter = !r.any_fighter;
            }
            note(ui, t("any_fighter_note"));
        });
        if r.balance == Balance::Balanced {
            ui.add_space(6.0);
            card(ui, t("limits_title"), |ui| {
                for (i, l) in LIMITS.iter().enumerate() {
                    let mut set = r.limit(i);
                    let name = t(&format!("limit_{}", l.id));
                    ui.horizontal(|ui| {
                        if mark(ui, set.on, name) {
                            set.on = !set.on;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let size = vec2(56.0, 34.0);
                            let more = slab_sized(ui, "+", Paint::Slate, size, set.on && set.value < l.max);
                            let text = if set.on { l.shown(set.value) } else { t("limit_none").into() };
                            ui.allocate_ui(vec2(110.0, 34.0), |ui| {
                                ui.centered_and_justified(|ui| {
                                    ui.label(RichText::new(text).font(title(18.0)));
                                });
                            });
                            let less = slab_sized(ui, "-", Paint::Slate, size, set.on && set.value > l.min);
                            let by = i32::from(more.clicked()) - i32::from(less.clicked());
                            set.value = (set.value + by * l.step).clamp(l.min, l.max);
                        });
                    });
                    note(ui, t(&format!("limit_{}_note", l.id)));
                    if set != r.limit(i) {
                        r.set_limit(i, LimitSet { ..set });
                    }
                }
                if slab(ui, t("limits_usual"), Paint::Slate, 40.0, true).clicked() {
                    r.usual_limits();
                }
            });
        }
        ui.add_space(6.0);
        card(ui, t("mechanics_title"), |ui| {
            let names = Mode::ALL.map(|m| t(&format!("rules_{}", m.id())));
            let at = Mode::ALL.iter().position(|m| *m == r.mode).unwrap_or(0);
            if let Some(i) = choices(ui, &names, at, true) {
                r.mode = Mode::ALL[i];
            }
            note(ui, t(&format!("rules_{}_note", r.mode.id())));
            note(ui, t("rules_version"));
            if r.mode != Mode::Custom {
                return;
            }
            ui.horizontal(|ui| {
                let size = vec2((ui.available_width() - 10.0) / 2.0, 40.0);
                if slab_sized(ui, t("rules_all"), Paint::Slate, size, true).clicked() {
                    r.custom = (0..RULES.len()).collect();
                }
                if slab_sized(ui, t("rules_none"), Paint::Slate, size, true).clicked() {
                    r.custom.clear();
                }
            });
            for pair in (0..RULES.len()).collect::<Vec<_>>().chunks(2) {
                ui.columns(2, |c| {
                    for (ui, &i) in c.iter_mut().zip(pair) {
                        let on = r.custom.contains(&i);
                        if mark(ui, on, t(&format!("rule_{}", RULES[i]))) {
                            r.set_rule(i, !on);
                        }
                        note(ui, t(&format!("rule_{}_note", RULES[i])));
                    }
                });
                ui.add_space(4.0);
            }
        });
        if self.rules != before {
            self.save();
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else { return };
        let mut keep = true;
        let shown = egui::Modal::new(egui::Id::unique("dialog")).show(ctx, |ui| {
            ui.set_width(440.0);
            let (name, body, go, paint) = match &dialog {
                Dialog::Say { title, text } => (title.as_str(), text.clone(), None, Paint::Primary),
                Dialog::Restore(info) => {
                    let (d, m, y) = date(info.created_ms);
                    let key = if self.data().exists() { "restore_ask_replace" } else { "restore_ask" };
                    let body = tf(key, &[&info.name, &format!("{d:02}/{m:02}/{y}")]);
                    (t("restore_title"), body, Some(t("restore_go")), Paint::Primary)
                }
                Dialog::Whose { .. } => (
                    "Nova senha para um jogador",
                    "Digite o usuário dele. A senha antiga para de valer e ele sai de todos os aparelhos. Confirme antes que é mesmo o dono da conta.".to_string(),
                    Some("Criar senha"),
                    Paint::Primary,
                ),
                Dialog::Picture { .. } => (
                    "Remover a imagem de um jogador",
                    "Digite o usuário dele. O cartão volta a mostrar o lutador para todo mundo.".to_string(),
                    Some("Remover"),
                    Paint::Danger,
                ),
                Dialog::Password { name, temp } => (
                    "Senha provisória",
                    format!("Usuário: {name}\nSenha: {temp}\n\nMande só para esse jogador. Ela não aparece de novo aqui."),
                    Some("Copiar e fechar"),
                    Paint::Primary,
                ),
                Dialog::Delete { .. } => (
                    t("delete_title"),
                    tf("delete_ask", &[t("delete_word")]),
                    Some(t("delete_go")),
                    Paint::Danger,
                ),
                Dialog::Update(v) => (
                    "Parar e atualizar?",
                    match self.set.reach {
                        Reach::Tunnel => format!("Quem estiver jogando cai. O servidor volta sozinho na versão {v}, com um endereço novo no túnel."),
                        _ => format!("Quem estiver jogando cai. O servidor volta sozinho na versão {v}."),
                    },
                    Some("Atualizar"),
                    Paint::Danger,
                ),
                Dialog::Close => (
                    "Fechar o Wugen Server?",
                    "O servidor está no ar. Fechar encerra as partidas e desconecta os jogadores.".to_string(),
                    Some("Parar e fechar"),
                    Paint::Danger,
                ),
            };
            ui.label(RichText::new(name).font(title(22.0)));
            ui.label(body);
            let mut can = true;
            if let Dialog::Delete { typed } = &mut dialog {
                ui.add(TextEdit::singleline(typed).margin(vec2(10.0, 8.0)).desired_width(f32::INFINITY));
                can = typed.trim() == t("delete_word");
            }
            if let Dialog::Whose { typed } | Dialog::Picture { typed } = &mut dialog {
                ui.add(TextEdit::singleline(typed).char_limit(16).margin(vec2(10.0, 8.0)).desired_width(f32::INFINITY));
                can = !typed.trim().is_empty();
            }
            ui.add_space(6.0);
            let Some(go) = go else {
                keep = !slab(ui, t("ok"), Paint::Primary, 44.0, true).clicked();
                return false;
            };
            ui.horizontal(|ui| {
                let size = vec2((ui.available_width() - 10.0) / 2.0, 44.0);
                // (the password changed already)
                let done = matches!(dialog, Dialog::Password { .. });
                let no = if done { "Fechar" } else { t("cancel") };
                keep = !slab_sized(ui, no, Paint::Slate, size, true).clicked();
                slab_sized(ui, go, paint, size, can).clicked()
            })
            .inner
        });
        if shown.inner {
            match dialog {
                Dialog::Restore(info) => {
                    self.run(move |data| data.install().map(|()| Finished::Restored(info)));
                }
                Dialog::Whose { typed } => {
                    let name = typed.trim().to_string();
                    self.run(move |data| data.reset_password(&name).map(|temp| Finished::Password { name, temp }));
                }
                Dialog::Picture { typed } => {
                    let name = typed.trim().to_string();
                    self.run(move |data| data.remove_image(&name).map(|had| Finished::Picture { name, had }));
                }
                Dialog::Password { temp, .. } => ctx.copy_text(temp),
                Dialog::Delete { .. } => self.run(|data| data.delete().map(|()| Finished::Deleted)),
                Dialog::Close => {
                    self.closing = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Dialog::Update(_) => {
                    self.again = true;
                    if let Some(s) = &self.session {
                        s.request_stop();
                    }
                }
                Dialog::Say { .. } => {}
            }
        } else if keep && !shown.should_close() {
            self.dialog = Some(dialog);
        } else if matches!(dialog, Dialog::Restore(_)) {
            let _ = self.data().discard();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.poll();
        let status = self.shared.status();
        if status.idle() {
            self.session = None;
        }
        let ctx = ui.ctx().clone();
        let busy = !status.idle() || self.task.is_some();
        if busy && !self.closing && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // a backup or restore ends by itself in a moment
            if self.task.is_none() {
                self.dialog = Some(Dialog::Close);
            }
        }
        strike::beam(ui);
        let id = if self.on_rules { "rules" } else { "main" };
        egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 16)).show(ui, |ui| {
            ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| {
                // room for the scroll bar
                ui.set_width(ui.available_width() - 12.0);
                if self.on_rules && status.idle() {
                    self.rules_screen(ui);
                } else {
                    self.main(ui, &status);
                }
            });
        });
        self.dialogs(&ctx);
        self.update(&ctx, &status);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save();
        // waits for the server to close
        self.session = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_right() {
        assert_eq!(date(0), (1, 1, 1970));
        assert_eq!(date(1_798_243_200_000), (26, 12, 2026));
        assert_eq!(date(1_709_164_800_000), (29, 2, 2024));
    }
}
