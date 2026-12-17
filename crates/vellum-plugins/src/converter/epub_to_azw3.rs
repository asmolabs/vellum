use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::kf8;
use vellum_domain::{
    BookConverterPlugin, ConfigField, PluginDescriptor, PluginType, TestResult, VellumError,
    VellumPlugin, VellumResult,
};

pub struct EpubToAzw3ConverterPlugin {
    descriptor: PluginDescriptor,
}

/// Conversion engine selected by the `engine` setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// Calibre when `ebook-convert` is found, else the native writer.
    Auto,
    /// Always the built-in Rust KF8 writer.
    Native,
    /// Calibre only (error when missing).
    Calibre,
}

impl Engine {
    pub fn from_config(config: &HashMap<String, Value>) -> Self {
        match config
            .get("engine")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("native" | "rust" | "natif") => Self::Native,
            Some("calibre") => Self::Calibre,
            _ => Self::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Native => "native",
            Self::Calibre => "calibre",
        }
    }
}

/// What a conversion will actually run.
enum Resolved {
    Native,
    Calibre(PathBuf),
}

impl Default for EpubToAzw3ConverterPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl EpubToAzw3ConverterPlugin {
    pub fn new() -> Self {
        Self {
            descriptor: PluginDescriptor {
                id: "converter-epub-to-azw3".to_string(),
                name: "Convertisseur Kindle AZW3 (EPUB ➔ AZW3)".to_string(),
                description: "Convertit un EPUB au format Kindle AZW3 (KF8) pour le transfert sur Kindle : moteur Rust natif intégré, ou Calibre (ebook-convert) s'il est installé."
                    .to_string(),
                version: "2.0.0".to_string(),
                plugin_type: PluginType::Conversion,
                external: false,
                command: None,
                supported_extensions: Vec::new(),
                source_format: Some("epub".to_string()),
                target_format: Some("azw3".to_string()),
                config_schema: vec![
                    ConfigField::new(
                        "engine",
                        "Moteur de conversion",
                        "select",
                        Value::String(Engine::Auto.as_str().to_string()),
                        "auto : Calibre s'il est installé, sinon moteur natif ; native : toujours le moteur Rust intégré ; calibre : exiger Calibre",
                    )
                    .with_options(vec!["auto", "native", "calibre"]),
                    ConfigField::new(
                        "calibreConvertPath",
                        "Chemin vers ebook-convert",
                        "string",
                        Value::String(String::new()),
                        "Chemin optionnel vers l'outil Calibre ebook-convert (détecté automatiquement par défaut)",
                    ),
                ],
            },
        }
    }

    fn resolve_engine(config: &HashMap<String, Value>) -> VellumResult<Resolved> {
        match Engine::from_config(config) {
            Engine::Native => Ok(Resolved::Native),
            Engine::Auto => Ok(Self::resolve_ebook_convert(config).map_or(Resolved::Native, Resolved::Calibre)),
            Engine::Calibre => Self::resolve_ebook_convert(config).map(Resolved::Calibre).ok_or_else(|| {
                VellumError::Unsupported(
                    "Conversion EPUB ➔ AZW3 impossible : Calibre (ebook-convert) n'est pas installé. Installez Calibre (calibre-ebook.com), indiquez le chemin d'ebook-convert dans les réglages du plugin ou choisissez le moteur « native »."
                        .to_string(),
                )
            }),
        }
    }

    fn convert_with_calibre(
        bin: &Path,
        input_file: &Path,
        output_file: &Path,
    ) -> VellumResult<PathBuf> {
        if let Some(parent) = output_file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let out = Command::new(bin)
            .arg(input_file)
            .arg(output_file)
            .args(["--output-profile", "kindle"])
            .output()
            .map_err(|e| {
                VellumError::Plugin(format!("Impossible d'exécuter ebook-convert: {e}"))
            })?;

        if !out.status.success() || !output_file.exists() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(VellumError::Plugin(format!(
                "Échec conversion EPUB ➔ AZW3: {}",
                stderr.trim()
            )));
        }

        Ok(output_file.to_path_buf())
    }

    fn convert_native(input_file: &Path, output_file: &Path) -> VellumResult<PathBuf> {
        // Last-resort safety net: the EPUB is untrusted input and a panic in the native engine
        // (or a third-party decoder) must not bring the application down
        let summary = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            kf8::convert_epub_to_azw3(input_file, output_file)
        }))
        .map_err(|panic| {
            let detail = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("erreur inconnue");
            let _ = std::fs::remove_file(output_file);
            VellumError::Plugin(format!(
                "Échec conversion EPUB ➔ AZW3 (moteur natif) : EPUB invalide ou non pris en charge ({detail})"
            ))
        })??;
        tracing::info!(
            "EPUB ➔ AZW3 natif : {} octets de texte, {} enregistrements, {} ressources, {} entrées de sommaire",
            summary.text_length,
            summary.text_records,
            summary.resources,
            summary.toc_entries
        );
        Ok(output_file.to_path_buf())
    }

    fn resolve_ebook_convert(config: &HashMap<String, Value>) -> Option<PathBuf> {
        if let Some(custom) = config
            .get("calibreConvertPath")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let p = PathBuf::from(custom);
            if p.exists() {
                return Some(p);
            }
        }

        let candidates = [
            "/Applications/calibre.app/Contents/MacOS/ebook-convert",
            "/opt/homebrew/bin/ebook-convert",
            "/usr/local/bin/ebook-convert",
            "/usr/bin/ebook-convert",
        ];
        if let Some(p) = candidates.iter().map(Path::new).find(|p| p.exists()) {
            return Some(p.to_path_buf());
        }
        // Only fall back to PATH when the tool is really there, so a missing Calibre gives a clear error
        std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join("ebook-convert"))
                .find(|p| p.is_file())
        })
    }
}

impl VellumPlugin for EpubToAzw3ConverterPlugin {
    fn descriptor(&self) -> &PluginDescriptor {
        &self.descriptor
    }

    fn test_configuration(&self, config: &HashMap<String, Value>) -> TestResult {
        match (Engine::from_config(config), Self::resolve_engine(config)) {
            (_, Ok(Resolved::Calibre(bin))) => TestResult::ok(format!(
                "Conversion via Calibre ebook-convert : {}",
                bin.display()
            )),
            (Engine::Auto, Ok(Resolved::Native)) => TestResult::ok(
                "Calibre introuvable : conversion avec le moteur AZW3 natif intégré (100% Rust).",
            ),
            (_, Ok(Resolved::Native)) => {
                TestResult::ok("Conversion avec le moteur AZW3 natif intégré (100% Rust).")
            }
            (_, Err(e)) => TestResult::error(e.to_string()),
        }
    }
}

impl BookConverterPlugin for EpubToAzw3ConverterPlugin {
    fn source_format(&self) -> &'static str {
        "epub"
    }

    fn target_format(&self) -> &'static str {
        "azw3"
    }

    fn can_convert(&self, from_ext: &str, to_ext: &str) -> bool {
        from_ext.eq_ignore_ascii_case("epub") && to_ext.eq_ignore_ascii_case("azw3")
    }

    fn convert(
        &self,
        input_file: &Path,
        output_file: &Path,
        config: &HashMap<String, Value>,
    ) -> VellumResult<PathBuf> {
        match Self::resolve_engine(config)? {
            Resolved::Native => Self::convert_native(input_file, output_file),
            Resolved::Calibre(bin) => Self::convert_with_calibre(&bin, input_file, output_file),
        }
    }
}
