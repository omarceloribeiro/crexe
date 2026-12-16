//! Native, optional desktop configuration. CLI execution never starts a GUI runtime.
use super::{
    config,
    config_editor::{Editor, KeyChange},
};
use anyhow::Result;
use eframe::egui;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

pub(crate) fn open(path: Option<&Path>, import: Option<&Path>) -> Result<()> {
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
        anyhow::bail!(
            "Configurações requer um desktop. Use --help e --config no terminal sem display."
        );
    }
    let path = path
        .map(PathBuf::from)
        .map(Ok)
        .unwrap_or_else(config::default_path)?;
    let mut editor = Editor::load(&path)?;
    if let Some(import) = import {
        editor.import(import)?;
    }
    let imported = import.is_some();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([680.0, 640.0])
            .with_min_inner_size([460.0, 440.0]),
        ..Default::default()
    };
    eframe::run_native("CREXE — Configurações", options, Box::new(move |cc| {
        #[cfg(windows)]
        unsafe { windows_sys::Win32::System::Console::FreeConsole(); }
        cc.egui_ctx.set_theme(egui::Theme::Light);
        Ok(Box::new(Window { editor, key: String::new(), remove_key: false, models: Vec::new(), import_path: String::new(),
            status: if imported { "TOML importado para revisão. Clique em Salvar para aplicar.".into() } else { String::new() },
            pending: None,
            prompt_key: "generate",
            sdk_states: Default::default(), reader: super::reader_desktop::Controller::default() }))
    })).map_err(|_| anyhow::anyhow!("Não foi possível abrir a tela de configuração. Verifique se há uma sessão gráfica disponível."))
}

enum Reply {
    Saved(Editor, String),
    Models(Vec<String>),
    Loaded(Editor),
    Sdk(&'static str, String),
}
struct Window {
    editor: Editor,
    key: String,
    remove_key: bool,
    models: Vec<String>,
    import_path: String,
    status: String,
    prompt_key: &'static str,
    sdk_states: std::collections::BTreeMap<&'static str, String>,
    pending: Option<mpsc::Receiver<Result<Reply>>>,
    reader: super::reader_desktop::Controller,
}

impl Window {
    fn key_change(&self) -> KeyChange {
        if self.remove_key {
            KeyChange::Remove
        } else if self.key.is_empty() {
            KeyChange::Keep
        } else {
            KeyChange::Replace(self.key.clone())
        }
    }
    fn work(&mut self, ctx: &egui::Context, task: impl FnOnce() -> Result<Reply> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.status = "Aguarde…".into();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(task());
            ctx.request_repaint();
        });
    }
    fn prompts_ui(&mut self, ui: &mut egui::Ui) {
        use crate::prompts::CATALOG;
        egui::ComboBox::from_label("Prompt")
            .selected_text(self.prompt_key)
            .show_ui(ui, |ui| {
                for t in CATALOG {
                    let label = if self.editor.prompts.contains_key(t.key) {
                        format!("{} •", t.key)
                    } else {
                        t.key.into()
                    };
                    ui.selectable_value(&mut self.prompt_key, t.key, label);
                }
            });
        let t = CATALOG.iter().find(|t| t.key == self.prompt_key).unwrap();
        let mut body = self
            .editor
            .prompts
            .get(t.key)
            .cloned()
            .unwrap_or_else(|| t.default.to_string());
        ui.small("Mantenha os marcadores {{…}} do padrão. {{contract}} inclui regras fixas. O modelo recebe este texto. Não inclua chaves nem outros segredos.");
        let id = egui::Id::new(("prompt", t.key));
        let replaced =
            ui.is_enabled() && crate::edit::replace_accessible_text(ui.ctx(), id, &mut body);
        let response = ui.add(
            egui::TextEdit::multiline(&mut body)
                .id(id)
                .desired_width(f32::INFINITY)
                .desired_rows(6),
        );
        if response.changed() || replaced {
            if body == t.default {
                self.editor.prompts.remove(t.key);
            } else {
                self.editor.prompts.insert(t.key.into(), body);
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Restaurar este prompt").clicked() {
                self.editor.prompts.remove(t.key);
            }
            if ui.button("Restaurar todos").clicked() {
                self.editor.prompts.clear();
            }
        });
        if let Err(e) = crate::prompts::validate(&self.editor.prompts, None) {
            ui.colored_label(ui.visuals().error_fg_color, e.to_string());
        }
        ui.small("Clique em Salvar para aplicar.");
    }

    fn profiles_ui(&mut self, ui: &mut egui::Ui) {
        let preferred = &mut self.editor.preferred_profile;
        let label = match preferred.as_deref() {
            None => "Padrão do sistema",
            Some("none") => "Nenhum — o modelo escolhe",
            Some(p) => p,
        };
        egui::ComboBox::from_label("Perfil preferencial")
            .selected_text(label)
            .show_ui(ui, |ui| {
                ui.selectable_value(preferred, None, "Padrão do sistema");
                ui.selectable_value(preferred, Some("none".into()), "Nenhum — o modelo escolhe");
                for &p in crate::profiles::candidates() {
                    ui.selectable_value(preferred, Some(p.into()), p);
                }
            });
        ui.small("Você pode descrever a tecnologia na receita. Um perfil explícito na receita ou na linha de comando tem prioridade. Clique em Salvar para aplicar.");
        #[cfg(windows)]
        {
            let tools = &mut self.editor.execution.allowed_tools;
            let mut enabled = tools.iter().any(|s| s == "winapp");
            if ui
                .checkbox(
                    &mut enabled,
                    "Autorizar WinApp CLI nas ferramentas de execução (WinUI 3)",
                )
                .changed()
            {
                if enabled {
                    tools.push("winapp".into());
                } else {
                    tools.retain(|s| s != "winapp");
                }
                self.sdk_states.remove("dotnet-winui3");
            }
        }
        ui.small("Validar compila um exemplo local, sem IA. Algumas dependências vêm do NuGet. Instalar sempre pede confirmação.");
        for &profile in crate::profiles::candidates() {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.strong(profile);
                if ui.button("Validar").clicked() {
                    self.sdk_job(ui.ctx(), profile, false);
                }
                if ui.button("Instalar…").clicked() {
                    self.confirm_install(ui.ctx(), profile);
                }
            });
            if let Ok(r) = crate::profiles::requirements(profile) {
                ui.small(r.sdk);
            }
            if profile == "dotnet-winui3" {
                ui.hyperlink_to(
                    "Instalador do Windows App Runtime 2",
                    "https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads",
                );
            }
            ui.label(
                self.sdk_states
                    .get(profile)
                    .map_or("Não validado", String::as_str),
            );
        }
    }

    fn confirm_install(&mut self, ctx: &egui::Context, profile: &'static str) {
        let hint = crate::sdk::installation_hint(profile);
        let agreements = if cfg!(windows) {
            " Ao continuar com o WinGet, você aceita os termos da fonte e dos pacotes indicados."
        } else {
            ""
        };
        let confirm = rfd::MessageDialog::new()
            .set_title(format!("Instalar · {profile}"))
            .set_description(format!("{hint}\n\nPode ser necessário baixar componentes ou autorizar alterações no sistema.{agreements}\nContinuar?"))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        if confirm != rfd::MessageDialogResult::Yes {
            self.sdk_states
                .insert(profile, "Instalação cancelada.".into());
        } else if !cfg!(windows) && profile.starts_with("dotnet-") {
            ctx.open_url(egui::OpenUrl::new_tab(
                "https://dotnet.microsoft.com/download/dotnet/8.0",
            ));
            self.sdk_states.insert(
                profile,
                "Conclua o instalador oficial do SDK 8. Depois reabra o CREXE e valide.".into(),
            );
        } else {
            self.sdk_job(ctx, profile, true);
        }
    }

    fn sdk_job(&mut self, ctx: &egui::Context, profile: &'static str, install: bool) {
        let editor = self.editor.clone();
        self.sdk_states.insert(
            profile,
            if install {
                "Instalando…"
            } else {
                "Compilando e testando…"
            }
            .into(),
        );
        self.work(ctx, move || {
            let settings = editor.sdk_settings()?;
            let status = if install {
                crate::sdk::install(profile, &settings).unwrap_or_else(|e| {
                    format!(
                        "Instalação não confirmada. {}",
                        crate::truncate(&format!("{e:#}"), 650)
                    )
                })
            } else {
                crate::sdk::status(crate::sdk::validate(profile, &settings))
            };
            Ok(Reply::Sdk(profile, status))
        });
    }

    fn clear_key(&mut self) {
        self.key.clear();
        self.remove_key = false;
    }
}

impl eframe::App for Window {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.reader.poll();
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    match result {
                        Ok(Reply::Saved(editor, message)) => {
                            self.editor = editor;
                            self.clear_key();
                            self.status = message;
                        }
                        Ok(Reply::Models(models)) => {
                            self.status = format!(
                                "Conexão OK. {} modelos disponíveis. Nenhum programa foi gerado.",
                                models.len()
                            );
                            self.models = models;
                        }
                        Ok(Reply::Sdk(profile, message)) => {
                            self.status = format!("{profile} · {message}");
                            self.sdk_states.insert(profile, message);
                        }
                        Ok(Reply::Loaded(editor)) => {
                            self.editor = editor;
                            self.clear_key();
                            self.models.clear();
                            self.status = "Configuração carregada. Revise antes de salvar.".into();
                        }
                        Err(error) => self.status = error.to_string(),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.status = "A operação não foi concluída. Recarregue a configuração antes de tentar novamente.".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if (self.pending.is_some() || self.reader.preparing())
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, ui.visuals().panel_fill);
        egui::Frame::central_panel(ui.style()).inner_margin(18.0).show(ui, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(12.0);
            ui.heading("Creative Executable");
            self.reader.ui(ui, &self.editor.path, self.pending.is_some());
            ui.add_space(12.0);
            ui.separator();
            ui.label("Escolha quem vai gerar seus programas.");
            ui.add_space(12.0);
            ui.add_enabled_ui(self.pending.is_none() && !self.reader.preparing(), |ui| {
                let mut selected = self.editor.profile.clone();
                egui::ComboBox::from_label("Perfil / provider").selected_text(&selected).show_ui(ui, |ui| {
                    for name in self.editor.profiles() { ui.selectable_value(&mut selected, name.clone(), name); }
                });
                if selected != self.editor.profile {
                    match self.editor.select(&selected) {
                        Ok(()) => { self.clear_key(); self.models.clear(); self.status = "Perfil selecionado. Edições não salvas do perfil anterior foram descartadas.".into(); }
                        Err(e) => self.status = e.to_string(),
                    }
                }
                ui.horizontal(|ui| {
                    ui.label("Serviço:");
                    ui.label(self.editor.provider.kind.label());
                });
                ui.label("Modelo");
                ui.add(egui::TextEdit::singleline(&mut self.editor.provider.model).desired_width(f32::INFINITY));
                if !self.models.is_empty() {
                    egui::ComboBox::from_label("Modelos disponíveis").selected_text("Escolher da lista").show_ui(ui, |ui| {
                        for model in &self.models { ui.selectable_value(&mut self.editor.provider.model, model.clone(), model); }
                    });
                }
                ui.small("Você também pode digitar o nome do modelo. A lista não garante compatibilidade de geração.");
                ui.horizontal(|ui| {
                    ui.label("Tentativas máximas");
                    ui.add(egui::DragValue::new(&mut self.editor.execution.max_provider_requests).range(1..=10));
                });
                ui.small("Para receitas .crexe, inclui a geração inicial e as correções de compilação/teste.");
                ui.small("Um leitor novo usa uma chamada adicional para planejar; o limite acima vale para gerar e corrigir o código. Leitores em cache não chamam o modelo.");
                let attempts = self.editor.execution.attempts(self.editor.provider.max_output_tokens, None);
                ui.small(format!("Receitas: até {attempts} tentativas; orçamento total de saída: {} tokens.", self.editor.execution.output_budget(self.editor.provider.max_output_tokens)));
                ui.add_space(12.0);
                ui.label(if self.editor.provider.credential.is_some() { "Chave: referência salva no cofre (verificada ao testar ou usar)." }
                    else if self.editor.provider.api_key_env.is_some() { "Chave: não salva no cofre. Configuração por variável de ambiente disponível." }
                    else { "Chave: não configurada (normal no Ollama local)." });
                ui.add_enabled_ui(!self.remove_key, |ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.key).password(true).hint_text("Nova API key — deixe vazio para manter").desired_width(f32::INFINITY));
                });
                if self.editor.provider.credential.is_some() {
                    ui.checkbox(&mut self.remove_key, "Remover chave salva ao salvar");
                    if self.remove_key && self.editor.provider.api_key_env.is_some() { ui.small("Após remover, a configuração legada por variável de ambiente volta a valer."); }
                }
                ui.small("A chave digitada só é persistida ao salvar, no cofre deste usuário.");
                if ui.button("Testar conexão / atualizar modelos").clicked() {
                    let editor = self.editor.clone(); let change = self.key_change();
                    self.work(&ctx, move || editor.models(&change).map(Reply::Models));
                }
                ui.small("Consulta a lista de modelos; não gera código nem consome tokens de geração.");
                ui.add_space(10.0);
                ui.collapsing("Perfis de compilação e SDKs", |ui| self.profiles_ui(ui));
                ui.collapsing("Prompts de geração", |ui| self.prompts_ui(ui));
                ui.collapsing("Avançado", |ui| {
                    let mut limited = self.editor.execution.max_output_tokens_total.is_some();
                    if ui.checkbox(&mut limited, "Limitar total de tokens de saída").changed() {
                        self.editor.execution.max_output_tokens_total = limited.then(|| self.editor.execution.output_budget(self.editor.provider.max_output_tokens));
                    }
                    if let Some(cap) = &mut self.editor.execution.max_output_tokens_total {
                        ui.add(egui::DragValue::new(cap).range(128..=655360));
                        ui.small("Este teto inclui o planejamento do leitor e pode reduzir o número efetivo de tentativas.");
                    }
                    ui.label("Endereço do provider");
                    ui.add(egui::TextEdit::singleline(&mut self.editor.provider.base_url).desired_width(f32::INFINITY));
                    ui.small("Trocar o endereço exige informar novamente ou remover a chave salva.");
                    ui.horizontal(|ui| { ui.label("Timeout (segundos)"); ui.add(egui::DragValue::new(&mut self.editor.provider.timeout_seconds).range(1..=1800)); });
                    ui.horizontal(|ui| { ui.label("Tokens de saída"); ui.add(egui::DragValue::new(&mut self.editor.provider.max_output_tokens).range(128..=65536)); });
                    if self.editor.provider.kind == config::Kind::Ollama {
                        ui.horizontal(|ui| { ui.label("Contexto"); ui.add(egui::DragValue::new(&mut self.editor.provider.context_tokens).range(512..=131072)); });
                    }
                    if self.editor.provider.kind == config::Kind::Deepseek {
                        let mut thinking = self.editor.provider.thinking.unwrap_or(false);
                        if ui.checkbox(&mut thinking, "Habilitar raciocínio").changed() {
                            self.editor.provider.thinking = Some(thinking);
                        }
                        ui.small("Raciocínio pode aumentar o tempo e o uso de tokens; pode exigir mais tokens de saída.");
                    }
                });
                ui.collapsing("Importar configurações de um TOML", |ui| {
                    ui.label("Caminho do arquivo (por exemplo, config.example.toml editado)");
                    ui.add(egui::TextEdit::singleline(&mut self.import_path).desired_width(f32::INFINITY));
                    ui.small("Importa o provider padrão e seus parâmetros. Preserva as regras de execução locais.");
                    if ui.button("Carregar para revisão").clicked() {
                        let path = PathBuf::from(self.import_path.trim().trim_matches('"')); let mut editor = self.editor.clone();
                        self.work(&ctx, move || { editor.import(&path)?; Ok(Reply::Loaded(editor)) });
                    }
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("Salvar").clicked() {
                        let editor = self.editor.clone(); let change = self.key_change();
                        self.work(&ctx, move || editor.save(change).map(|(e,m)| Reply::Saved(e,m)));
                    }
                    if ui.button("Recarregar").clicked() {
                        let path = self.editor.path.clone();
                        self.work(&ctx, move || Editor::load(&path).map(Reply::Loaded));
                    }
                    if ui.button("Fechar").clicked() { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
                });
            });
            ui.add_space(8.0);
            if self.pending.is_some() { ui.spinner(); }
            ui.label(&self.status);
            ui.separator();
            ui.small(format!("Configuração ativa: {}", self.editor.path.display()));
            ui.small("As mudanças afetam a próxima execução. Nenhum provider pago é escolhido automaticamente.");
        });
        });
    }
}
