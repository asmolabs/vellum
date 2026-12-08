//! Réglages de l'application persistés en base, avec les secrets rangés dans `SecretStore`.
//! L'interface passe par ces méthodes plutôt que par le dépôt de paramètres.

use std::sync::Arc;

use vellum_domain::{CloudSyncConfig, ParamStore, SmtpConfig, VellumResult};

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
/// synchronisation et SMTP (secrets toujours dans `SecretStore`).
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
