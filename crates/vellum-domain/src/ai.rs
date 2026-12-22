//! Modèles du domaine pour la configuration des moteurs d'IA (CLI locaux comme `agy`, `claude`,
//! `gemini`, tout CLI personnalisé, ou serveurs HTTP Ollama / compatibles `OpenAI`).

use serde::{Deserialize, Serialize};

/// Type de moteur d'IA utilisé par Vellum (détection de série/titre, assistant de lecture, traduction).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AiBackendKind {
    /// Google Antigravity CLI (`agy --print`). Défaut recommandé si installé : utilise la session connectée sans clé API.
    #[default]
    AgyCli,
    /// Anthropic Claude Code CLI (`claude -p`).
    ClaudeCli,
    /// Google Gemini CLI (`gemini -p`).
    GeminiCli,
    /// Tout autre outil CLI en ligne de commande (ex: `codex`, `llm`, script personnalisé) avec gabarit d'arguments ou `stdin`.
    CustomCli,
    /// Serveur local Ollama compatible `/v1/chat/completions`.
    OllamaHttp,
    /// API HTTP compatible `OpenAI` (`OpenAI`, `LM Studio`, `Mistral`, `vLLM`, etc.).
    OpenAiHttp,
}

impl AiBackendKind {
    pub const fn all() -> &'static [Self] {
        &[
            Self::AgyCli,
            Self::ClaudeCli,
            Self::GeminiCli,
            Self::CustomCli,
            Self::OllamaHttp,
            Self::OpenAiHttp,
        ]
    }

    pub const fn as_code(self) -> &'static str {
        match self {
            Self::AgyCli => "agy_cli",
            Self::ClaudeCli => "claude_cli",
            Self::GeminiCli => "gemini_cli",
            Self::CustomCli => "custom_cli",
            Self::OllamaHttp => "ollama_http",
            Self::OpenAiHttp => "openai_http",
        }
    }

    pub fn from_code_or_label(raw: &str) -> Self {
        let norm = raw.trim().to_ascii_lowercase();
        match norm.as_str() {
            "agy_cli" | "agy" | "antigravity" => Self::AgyCli,
            "claude_cli" | "claude" | "claude-code" => Self::ClaudeCli,
            "gemini_cli" | "gemini" => Self::GeminiCli,
            "custom_cli" | "custom" => Self::CustomCli,
            "ollama_http" | "ollama" | "local ollama" => Self::OllamaHttp,
            "openai_http" | "openai" => Self::OpenAiHttp,
            _ if norm.contains("antigravity") || norm.contains("agy") => Self::AgyCli,
            _ if norm.contains("claude") => Self::ClaudeCli,
            _ if norm.contains("gemini") => Self::GeminiCli,
            _ if norm.contains("custom cli") || norm.contains("autre cli") => Self::CustomCli,
            _ if norm.contains("ollama") => Self::OllamaHttp,
            _ if norm.contains("openai") || norm.contains("lm studio") => Self::OpenAiHttp,
            _ => Self::AgyCli,
        }
    }

    pub const fn is_cli(self) -> bool {
        matches!(
            self,
            Self::AgyCli | Self::ClaudeCli | Self::GeminiCli | Self::CustomCli
        )
    }

    pub const fn default_binary_name(self) -> Option<&'static str> {
        match self {
            Self::AgyCli => Some("agy"),
            Self::ClaudeCli => Some("claude"),
            Self::GeminiCli => Some("gemini"),
            Self::CustomCli | Self::OllamaHttp | Self::OpenAiHttp => None,
        }
    }

    pub const fn default_http_url(self) -> &'static str {
        match self {
            Self::OpenAiHttp => "https://api.openai.com/v1",
            _ => "http://localhost:11434/v1",
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_custom_cli_args() -> String {
    "-p {prompt}".to_string()
}

fn default_http_base_url() -> String {
    "http://localhost:11434/v1".to_string()
}

/// Configuration persistée de l'assistant IA de Vellum.
///
/// La clé API éventuelle (`api_key`) n'est jamais écrite en clair dans `SQLite` :
/// `SettingsService` la stocke exclusivement via `SecretStore`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiAssistantConfig {
    #[serde(default)]
    pub backend: AiBackendKind,
    /// Nom ou chemin absolu du binaire CLI. Vide = détection automatique (`agy`, `claude`, `gemini`).
    #[serde(default)]
    pub cli_binary: String,
    /// Gabarit d'arguments pour `CustomCli` (jetons `{prompt}`, `{system}`, `{model}` remplacés sans passer par un shell).
    #[serde(default = "default_custom_cli_args")]
    pub custom_cli_args: String,
    /// Pour `CustomCli` : envoie le prompt complet sur `stdin` plutôt qu'en argument.
    #[serde(default)]
    pub custom_cli_use_stdin: bool,
    /// Identifiant de modèle optionnel (vide = modèle par défaut du CLI ; ex. `gemini-4-hydrogen-low`, `sonnet`, `qwen2.5:14b`).
    #[serde(default)]
    pub model: String,
    /// URL de base pour `OllamaHttp` ou `OpenAiHttp`.
    #[serde(default = "default_http_base_url")]
    pub http_base_url: String,
    /// Clé API en mémoire uniquement (rangée dans le trousseau `SecretStore`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Propose automatiquement la série, le numéro de tome et le titre nettoyé lors de l'import d'un livre.
    #[serde(default = "default_true")]
    pub auto_suggest_series_on_import: bool,
    /// Pré-coche le renommage du titre avec la série lors d'une suggestion IA.
    #[serde(default = "default_true")]
    pub auto_format_bracket_title: bool,
}

impl Default for AiAssistantConfig {
    fn default() -> Self {
        Self {
            backend: AiBackendKind::AgyCli,
            cli_binary: String::new(),
            custom_cli_args: default_custom_cli_args(),
            custom_cli_use_stdin: false,
            model: String::new(),
            http_base_url: default_http_base_url(),
            api_key: None,
            auto_suggest_series_on_import: true,
            auto_format_bracket_title: true,
        }
    }
}

impl AiAssistantConfig {
    /// Retourne le binaire configuré ou le nom par défaut du CLI choisi.
    pub fn effective_binary_spec(&self) -> Option<&str> {
        let trimmed = self.cli_binary.trim();
        if trimmed.is_empty() {
            self.backend.default_binary_name()
        } else {
            Some(trimmed)
        }
    }
}

/// Découpe un gabarit d'arguments CLI en jetons individuels (gestion des guillemets simples/doubles)
/// afin d'invoquer directement l'exécutable sans jamais évaluer de shell (`sh -c`).
pub fn tokenize_cli_args_template(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut has_token = false;
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '\'' if !in_double => {
                in_single = !in_single;
                has_token = true;
            }
            '"' if !in_single => {
                in_double = !in_double;
                has_token = true;
            }
            '\\' if !in_single => {
                if let Some(next_ch) = chars.next() {
                    current.push(next_ch);
                    has_token = true;
                }
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if has_token {
                    tokens.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            other => {
                current.push(other);
                has_token = true;
            }
        }
    }

    if has_token {
        tokens.push(current);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ai_backend_parsing_and_defaults() {
        let cfg = AiAssistantConfig::default();
        assert_eq!(cfg.backend, AiBackendKind::AgyCli);
        assert_eq!(cfg.effective_binary_spec(), Some("agy"));
        assert!(cfg.auto_suggest_series_on_import);

        assert_eq!(
            AiBackendKind::from_code_or_label("Antigravity CLI (agy)"),
            AiBackendKind::AgyCli
        );
        assert_eq!(
            AiBackendKind::from_code_or_label("Claude Code CLI"),
            AiBackendKind::ClaudeCli
        );
        assert_eq!(
            AiBackendKind::from_code_or_label("Ollama (Local - Gratuit)"),
            AiBackendKind::OllamaHttp
        );
        assert_eq!(
            AiBackendKind::from_code_or_label("OpenAI (GPT-4o)"),
            AiBackendKind::OpenAiHttp
        );
    }

    #[test]
    fn test_tokenize_cli_args_template_respects_quotes() {
        let args = tokenize_cli_args_template(
            r#"--no-session-persistence --tools "" --model {model} -p "{prompt}""#,
        );
        assert_eq!(
            args,
            vec![
                "--no-session-persistence",
                "--tools",
                "",
                "--model",
                "{model}",
                "-p",
                "{prompt}"
            ]
        );
    }
}
