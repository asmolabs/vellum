use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use vellum_domain::{
    BookConverterPlugin, ConfigField, PluginDescriptor, PluginType, TestResult, VellumError,
    VellumPlugin, VellumResult,
};

pub struct EpubToAzw3ConverterPlugin {
    descriptor: PluginDescriptor,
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
                description: "Convertit un EPUB au format Kindle AZW3 via Calibre (ebook-convert) pour le transfert sur Kindle."
                    .to_string(),
                version: "1.0.0".to_string(),
                plugin_type: PluginType::Conversion,
                external: false,
                command: None,
                supported_extensions: Vec::new(),
                source_format: Some("epub".to_string()),
                target_format: Some("azw3".to_string()),
                config_schema: vec![ConfigField::new(
                    "calibreConvertPath",
                    "Chemin vers ebook-convert",
                    "string",
                    Value::String(String::new()),
                    "Chemin optionnel vers l'outil Calibre ebook-convert (détecté automatiquement par défaut)",
                )],
            },
        }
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
        match Self::resolve_ebook_convert(config) {
            Some(bin) => TestResult::ok(format!("ebook-convert détecté : {}", bin.display())),
            None => TestResult::error(
                "Calibre ebook-convert introuvable. Installez Calibre pour convertir vers AZW3.",
            ),
        }
    }
}

impl BookConverterPlugin for EpubToAzw3ConverterPlugin {
    fn source_format(&self) -> &str {
        "epub"
    }

    fn target_format(&self) -> &str {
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
        let bin = Self::resolve_ebook_convert(config).ok_or_else(|| {
            VellumError::Unsupported(
                "Conversion EPUB ➔ AZW3 impossible : Calibre (ebook-convert) n'est pas installé. Installez Calibre (calibre-ebook.com) ou indiquez le chemin d'ebook-convert dans les réglages du plugin."
                    .to_string(),
            )
        })?;

        if let Some(parent) = output_file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let out = Command::new(&bin)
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
}
