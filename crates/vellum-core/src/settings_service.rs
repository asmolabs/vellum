//! Réglages de l'application persistés en base, avec les secrets rangés dans `SecretStore`.
//! L'interface passe par ces méthodes plutôt que par le dépôt de paramètres.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use vellum_domain::{
    AiAssistantConfig, AiBackendKind, CloudSyncConfig, ParamStore, SmtpConfig, VellumResult,
};
use vellum_plugins::translator::llm_client::{resolve_cli_binary, LlmClient};

const AI_CONFIG_PARAM_KEY: &str = "ai_assistant_config";
const AI_API_KEY_SECRET: &str = "ai_api_key";

/// Réglage simple de l'interface ou du serveur (clé gérée par le cœur, valeur texte).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppSetting {
    UiTheme,
    UiFontSize,
    WatchFolderPath,
    OpdsEnabled,
    OpdsLanEnabled,
}

impl AppSetting {
    fn key(self) -> &'static str {
        match self {
            Self::UiTheme => "ui_theme",
            Self::UiFontSize => "ui_font_size",
            Self::WatchFolderPath => "watch_folder_path",
            Self::OpdsEnabled => "opds_enabled",
            Self::OpdsLanEnabled => "opds_lan_enabled",
        }
    }
}

/// Réglages applicatifs : préférences d'interface, drapeaux serveur, configurations de
/// synchronisation, SMTP et assistant IA (secrets toujours dans `SecretStore`).
#[derive(Clone)]
pub struct SettingsService {
    param_repo: Arc<dyn ParamStore>,
}

impl SettingsService {
    pub fn new(param_repo: Arc<dyn ParamStore>) -> Self {
        Self { param_repo }
    }

    pub fn setting(&self, setting: AppSetting) -> Option<String> {
        self.param_repo.get_value(setting.key()).ok().flatten()
    }

    pub fn set_setting(&self, setting: AppSetting, value: &str) -> VellumResult<()> {
        self.param_repo.set_value(setting.key(), value)
    }

    pub fn set_setting_flag(&self, setting: AppSetting, enabled: bool) -> VellumResult<()> {
        self.set_setting(setting, if enabled { "true" } else { "false" })
    }

    /// Charge la configuration de l'assistant IA (`agy`, `claude`, `gemini`, CLI personnalisé ou HTTP)
    /// et réhydrate la clé API éventuelle depuis `SecretStore`.
    pub fn load_ai_config(&self) -> AiAssistantConfig {
        let mut cfg = match self.param_repo.get_value(AI_CONFIG_PARAM_KEY) {
            Ok(Some(raw)) => serde_json::from_str::<AiAssistantConfig>(&raw).unwrap_or_default(),
            _ => Self::detect_default_ai_config(),
        };
        let secrets = crate::SecretStore::default();
        if let Some(key) = secrets.get_secret(AI_API_KEY_SECRET) {
            if !key.trim().is_empty() {
                cfg.api_key = Some(key);
            }
        }
        cfg
    }

    /// Détecte automatiquement le meilleur CLI IA installé sur la machine (`agy` > `claude` > `gemini` > `Ollama`).
    pub fn detect_default_ai_config() -> AiAssistantConfig {
        let mut cfg = AiAssistantConfig::default();
        for kind in [
            AiBackendKind::AgyCli,
            AiBackendKind::ClaudeCli,
            AiBackendKind::GeminiCli,
        ] {
            if let Some(bin) = kind.default_binary_name() {
                if resolve_cli_binary(bin).is_some() {
                    cfg.backend = kind;
                    return cfg;
                }
            }
        }
        cfg
    }

    /// Persiste la configuration de l'assistant IA ; la clé API va dans `SecretStore`, jamais dans `SQLite`.
    pub fn save_ai_config(&self, config: &AiAssistantConfig) -> VellumResult<()> {
        let secrets = crate::SecretStore::default();
        match config.api_key.as_deref().map(str::trim) {
            Some(secret) if !secret.is_empty() => secrets.set_secret(AI_API_KEY_SECRET, secret)?,
            _ => secrets.delete_secret(AI_API_KEY_SECRET)?,
        }
        let mut persisted = config.clone();
        persisted.api_key = None;
        self.param_repo
            .set_value(AI_CONFIG_PARAM_KEY, &serde_json::to_string(&persisted)?)
    }

    /// Résout le chemin disque de l'exécutable CLI pour la configuration IA donnée.
    pub fn resolve_ai_cli_path(config: &AiAssistantConfig) -> Option<PathBuf> {
        config.effective_binary_spec().and_then(resolve_cli_binary)
    }

    /// Indique si le moteur IA configuré est disponible localement sans erreur évidente de prérequis.
    pub fn is_ai_backend_ready(config: &AiAssistantConfig) -> bool {
        if config.backend.is_cli() {
            Self::resolve_ai_cli_path(config).is_some()
        } else if config.backend == AiBackendKind::OpenAiHttp {
            !config.http_base_url.trim().is_empty()
                && config
                    .api_key
                    .as_deref()
                    .is_some_and(|k| !k.trim().is_empty())
        } else {
            !config.http_base_url.trim().is_empty()
        }
    }

    /// Liste les modèles disponibles pour la configuration IA donnée `(id, libellé)`.
    pub fn list_ai_models(config: &AiAssistantConfig) -> Result<Vec<(String, String)>, String> {
        let client = LlmClient::from_ai_config(config, 0.1);
        client.list_available_models().map_err(|e| e.to_string())
    }

    /// Teste une configuration IA en exécutant une requête minimale et retourne la réponse obtenue.
    pub fn test_ai_config(config: &AiAssistantConfig) -> Result<String, String> {
        let mut client = LlmClient::from_ai_config(config, 0.1);
        client.timeout = Duration::from_secs(35);
        let reply = client
            .chat("", "Réponds uniquement par le mot OK.")
            .map_err(|e| e.to_string())?;
        let trimmed = reply.trim();
        if trimmed.is_empty() {
            return Err("Réponse vide du moteur IA.".to_string());
        }
        let target = if config.backend.is_cli() {
            client.effective_cli_path().map_or_else(
                || config.backend.as_code().to_string(),
                |p| p.display().to_string(),
            )
        } else {
            client.base_url
        };
        Ok(format!("{target} → {trimmed}"))
    }

    /// Persists the cloud sync configuration; the Google client secret goes to the keychain,
    /// never into SQLite.
    pub fn save_cloud_sync_config(&self, config: &CloudSyncConfig) -> VellumResult<()> {
        let secrets = crate::SecretStore::default();
        match config.google_client_secret.as_deref().map(str::trim) {
            Some(secret) if !secret.is_empty() => {
                secrets.set_secret("gdrive_client_secret", secret)?
            }
            _ => secrets.delete_secret("gdrive_client_secret")?,
        }
        let mut persisted = config.clone();
        persisted.google_client_secret = None;
        self.param_repo
            .set_value("cloud_sync_config", &serde_json::to_string(&persisted)?)
    }

    /// Persists the SMTP configuration; the password goes to the keychain, never into SQLite.
    pub fn save_smtp_config(&self, config: &SmtpConfig) -> VellumResult<()> {
        let secrets = crate::SecretStore::default();
        if config.password.trim().is_empty() {
            secrets.delete_secret("smtp_password")?;
        } else {
            secrets.set_secret("smtp_password", &config.password)?;
        }
        let mut persisted = config.clone();
        persisted.password.clear();
        self.param_repo
            .set_value("smtp_config", &serde_json::to_string(&persisted)?)
    }

    /// Retourne la locale UI persistée dans `ParamRepository`, ou la locale système par défaut.
    pub fn get_ui_locale(&self) -> crate::i18n::Locale {
        match self.param_repo.get_value("ui_locale") {
            Ok(Some(code)) => crate::i18n::Locale::parse_code(&code),
            _ => crate::i18n::Locale::detect_system(),
        }
    }

    /// Persiste la locale UI choisie par l'utilisateur (`"fr"` ou `"en"`).
    pub fn set_ui_locale(&self, locale: crate::i18n::Locale) -> VellumResult<()> {
        self.param_repo.set_value("ui_locale", locale.as_code())
    }
}
