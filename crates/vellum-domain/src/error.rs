use thiserror::Error;

#[derive(Debug, Error)]
pub enum VellumError {
    #[error("Entité introuvable : {0}")]
    NotFound(String),

    #[error("Argument invalide : {0}")]
    InvalidArgument(String),

    #[error("État invalide : {0}")]
    InvalidState(String),

    #[error("Format ou opération non supporté : {0}")]
    Unsupported(String),

    #[error("Erreur d'entrée/sortie : {0}")]
    Io(#[from] std::io::Error),

    #[error("Erreur ZIP : {0}")]
    Zip(String),

    #[error("Erreur de sérialisation JSON : {0}")]
    Json(#[from] serde_json::Error),

    #[error("Erreur base de données : {0}")]
    Database(String),

    #[error("Erreur d'exécution de plugin : {0}")]
    Plugin(String),

    #[error("Commande externe : {0}")]
    ExternalCommand(String),

    #[error("Erreur système : {0}")]
    System(String),

    #[error("Livre introuvable : {0}")]
    BookNotFound(String),

    #[error("L'appareil {0} n'est pas connecté")]
    DeviceNotConnected(String),

    #[error("Aucun plugin pour l'appareil {0}")]
    DevicePluginNotFound(String),
}

impl VellumError {
    /// Stable code of the error kind, used by the UI to show a translated message
    /// (`error.<code>` in the locale tables) instead of the French `Display` text.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "not_found",
            Self::InvalidArgument(_) => "invalid_argument",
            Self::InvalidState(_) => "invalid_state",
            Self::Unsupported(_) => "unsupported",
            Self::Io(_) => "io",
            Self::Zip(_) => "zip",
            Self::Json(_) => "json",
            Self::Database(_) => "database",
            Self::Plugin(_) => "plugin",
            Self::ExternalCommand(_) => "external_command",
            Self::System(_) => "system",
            Self::BookNotFound(_) => "book_not_found",
            Self::DeviceNotConnected(_) => "device_not_connected",
            Self::DevicePluginNotFound(_) => "device_plugin_not_found",
        }
    }

    /// Variable part of the message (identifier, path, underlying cause…).
    pub fn detail(&self) -> String {
        match self {
            Self::NotFound(d)
            | Self::InvalidArgument(d)
            | Self::InvalidState(d)
            | Self::Unsupported(d)
            | Self::Zip(d)
            | Self::Database(d)
            | Self::Plugin(d)
            | Self::ExternalCommand(d)
            | Self::System(d)
            | Self::BookNotFound(d)
            | Self::DeviceNotConnected(d)
            | Self::DevicePluginNotFound(d) => d.clone(),
            Self::Io(e) => e.to_string(),
            Self::Json(e) => e.to_string(),
        }
    }
}

pub type VellumResult<T> = Result<T, VellumError>;
