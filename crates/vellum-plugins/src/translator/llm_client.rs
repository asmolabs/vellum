use regex::Regex;
use serde_json::{json, Value};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tracing::warn;
use vellum_domain::{
    tokenize_cli_args_template, AiAssistantConfig, AiBackendKind, VellumError, VellumResult,
};

#[derive(Clone)]
pub struct LlmClient {
    pub provider: String,
    pub backend: AiBackendKind,
    pub cli_binary: String,
    pub custom_cli_args: String,
    pub custom_cli_use_stdin: bool,
    pub base_url: String,
    pub model_name: String,
    pub api_key: String,
    pub temperature: f64,
    pub timeout: Duration,
}

pub type LlmTranslationClient = LlmClient;

/// Répertoires supplémentaires inspectés sur macOS/Linux (indispensable quand `Vellum.app` est lancé depuis le Finder avec un `PATH` minimal).
fn candidate_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(path_os) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_os));
    }
    if let Some(home) = dirs::home_dir() {
        for rel in [".local/bin", ".cargo/bin", "bin"] {
            let p = home.join(rel);
            if !dirs.contains(&p) {
                dirs.push(p);
            }
        }
    }
    for sys in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
        let p = PathBuf::from(sys);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    dirs
}

/// Construit une variable `PATH` enrichie pour les sous-processus CLI (ex: scripts Node `#!/usr/bin/env node` comme `claude` ou `gemini`).
pub fn enriched_cli_path_env() -> OsString {
    let dirs = candidate_bin_dirs();
    std::env::join_paths(dirs).unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default())
}

/// Retourne un répertoire temporaire / de travail garanti existant sur disque pour le sous-processus CLI
/// (protège contre un `TMPDIR` éphémère supprimé après le lancement de `Vellum.app`).
pub fn safe_cli_work_dir() -> PathBuf {
    let env_tmp = std::env::var_os("TMPDIR").map(PathBuf::from);
    resolve_valid_work_dir(env_tmp.as_deref())
}

fn resolve_valid_work_dir(candidate_tmpdir: Option<&Path>) -> PathBuf {
    if let Some(p) = candidate_tmpdir {
        if p.is_dir() && !p.to_string_lossy().contains("/oacp-") {
            return p.to_path_buf();
        }
    }
    if let Some(home) = dirs::home_dir() {
        let vellum_tmp = home.join(".vellum").join("tmp");
        if std::fs::create_dir_all(&vellum_tmp).is_ok() {
            return vellum_tmp;
        }
    }
    let sys_tmp = PathBuf::from("/tmp");
    if sys_tmp.is_dir() {
        return sys_tmp;
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Résout le chemin absolu d'un exécutable CLI (`agy`, `claude`, `gemini`, ou chemin personnalisé).
pub fn resolve_cli_binary(spec: &str) -> Option<PathBuf> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }

    let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
        dirs::home_dir().map(|h| h.join(rest))?
    } else {
        PathBuf::from(trimmed)
    };

    if expanded.components().count() > 1 || trimmed.contains('/') || trimmed.contains('\\') {
        return expanded.is_file().then_some(expanded);
    }

    for dir in candidate_bin_dirs() {
        let candidate = dir.join(&expanded);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

impl LlmClient {
    pub fn new(
        provider: impl Into<String>,
        base_url: impl Into<String>,
        model_name: impl Into<String>,
        api_key: Option<String>,
        temperature: f64,
    ) -> Self {
        let provider_str = provider.into();
        let backend = AiBackendKind::from_code_or_label(&provider_str);

        let raw_url = base_url.into();
        let trimmed_url = raw_url.trim().trim_end_matches('/');
        let normalized_url = if trimmed_url.is_empty() {
            backend.default_http_url().to_string()
        } else {
            trimmed_url.to_string()
        };

        let m = model_name.into();
        let model = m.trim().to_string();

        // Pour un backend CLI personnalisé, `base_url` peut transporter le chemin binaire si renseigné hors HTTP
        let cli_binary = if backend == AiBackendKind::CustomCli
            && !trimmed_url.is_empty()
            && !trimmed_url.starts_with("http://")
            && !trimmed_url.starts_with("https://")
        {
            trimmed_url.to_string()
        } else {
            String::new()
        };

        Self {
            provider: provider_str,
            backend,
            cli_binary,
            custom_cli_args: "-p {prompt}".to_string(),
            custom_cli_use_stdin: false,
            base_url: normalized_url,
            model_name: model,
            api_key: api_key.unwrap_or_default().trim().to_string(),
            temperature,
            timeout: Duration::from_secs(90),
        }
    }

    pub fn from_ai_config(cfg: &AiAssistantConfig, temperature: f64) -> Self {
        let raw_url = cfg.http_base_url.trim().trim_end_matches('/');
        let normalized_url = if raw_url.is_empty() {
            cfg.backend.default_http_url().to_string()
        } else {
            raw_url.to_string()
        };

        Self {
            provider: cfg.backend.as_code().to_string(),
            backend: cfg.backend,
            cli_binary: cfg.cli_binary.trim().to_string(),
            custom_cli_args: cfg.custom_cli_args.clone(),
            custom_cli_use_stdin: cfg.custom_cli_use_stdin,
            base_url: normalized_url,
            model_name: cfg.model.trim().to_string(),
            api_key: cfg
                .api_key
                .as_deref()
                .unwrap_or_default()
                .trim()
                .to_string(),
            temperature,
            timeout: Duration::from_secs(90),
        }
    }

    pub fn effective_cli_path(&self) -> Option<PathBuf> {
        let spec = if self.cli_binary.trim().is_empty() {
            self.backend.default_binary_name()?
        } else {
            self.cli_binary.trim()
        };
        resolve_cli_binary(spec)
    }

    pub fn chat(&self, system_prompt: &str, user_prompt: &str) -> VellumResult<String> {
        self.generate_completion(system_prompt, user_prompt)
    }

    pub fn generate_completion(
        &self,
        system_prompt: &str,
        user_prompt: &str,
    ) -> VellumResult<String> {
        if self.backend.is_cli() {
            return self.generate_cli_completion(system_prompt, user_prompt);
        }
        self.generate_http_completion(system_prompt, user_prompt)
    }

    fn effective_model_opt(&self) -> Option<&str> {
        let m = self.model_name.trim();
        if m.is_empty() || m.eq_ignore_ascii_case("default") {
            None
        } else {
            Some(m)
        }
    }

    fn generate_cli_completion(
        &self,
        system_prompt: &str,
        user_prompt: &str,
    ) -> VellumResult<String> {
        let bin_path = self.effective_cli_path().ok_or_else(|| {
            let wanted = if self.cli_binary.trim().is_empty() {
                self.backend.default_binary_name().unwrap_or("cli")
            } else {
                self.cli_binary.trim()
            };
            VellumError::Plugin(format!(
                "Exécutable IA introuvable : '{wanted}'. Vérifiez qu'il est installé ou renseignez son chemin dans Paramètres → IA."
            ))
        })?;

        let combined_prompt = if system_prompt.trim().is_empty() {
            user_prompt.trim().to_string()
        } else {
            format!(
                "Instructions :\n{}\n\n{}",
                system_prompt.trim(),
                user_prompt.trim()
            )
        };

        let work_dir = safe_cli_work_dir();
        let mut cmd = Command::new(&bin_path);
        cmd.env("PATH", enriched_cli_path_env());
        cmd.env("TMPDIR", &work_dir);
        cmd.env("NO_COLOR", "1");
        cmd.current_dir(&work_dir);

        let mut stdin_payload: Option<String> = None;

        match self.backend {
            AiBackendKind::AgyCli => {
                cmd.arg("--disable-slash-commands")
                    .arg("--effort")
                    .arg("low");
                if let Some(model) = self.effective_model_opt() {
                    cmd.arg("--model").arg(model);
                }
                cmd.arg(format!("--print={combined_prompt}"));
            }
            AiBackendKind::ClaudeCli => {
                cmd.arg("-p")
                    .arg("--no-session-persistence")
                    .arg("--tools")
                    .arg("");
                if !system_prompt.trim().is_empty() {
                    cmd.arg("--system-prompt").arg(system_prompt.trim());
                }
                if let Some(model) = self.effective_model_opt() {
                    cmd.arg("--model").arg(model);
                }
                stdin_payload = Some(user_prompt.trim().to_string());
            }
            AiBackendKind::GeminiCli => {
                if let Some(model) = self.effective_model_opt() {
                    cmd.arg("-m").arg(model);
                }
                cmd.arg("-p").arg(&combined_prompt);
            }
            AiBackendKind::CustomCli => {
                let raw_tokens = tokenize_cli_args_template(&self.custom_cli_args);
                let model_opt = self.effective_model_opt();
                let mut used_prompt_token = false;
                let mut idx = 0usize;
                while idx < raw_tokens.len() {
                    let tok = &raw_tokens[idx];
                    // Omit `--model {model}` pair when no model is configured
                    if (tok == "--model" || tok == "-m")
                        && raw_tokens.get(idx + 1).is_some_and(|n| n == "{model}")
                        && model_opt.is_none()
                    {
                        idx += 2;
                        continue;
                    }
                    if tok == "{model}" && model_opt.is_none() {
                        idx += 1;
                        continue;
                    }
                    if tok.contains("{prompt}") || tok.contains("{user_prompt}") {
                        used_prompt_token = true;
                    }
                    let rendered = tok
                        .replace("{prompt}", &combined_prompt)
                        .replace("{user_prompt}", user_prompt.trim())
                        .replace("{system}", system_prompt.trim())
                        .replace("{model}", model_opt.unwrap_or(""));
                    cmd.arg(rendered);
                    idx += 1;
                }
                if self.custom_cli_use_stdin || !used_prompt_token {
                    stdin_payload = Some(combined_prompt);
                }
            }
            AiBackendKind::OllamaHttp | AiBackendKind::OpenAiHttp => {}
        }

        run_command_with_timeout(&mut cmd, stdin_payload.as_deref(), self.timeout, &bin_path)
    }

    fn generate_http_completion(
        &self,
        system_prompt: &str,
        user_prompt: &str,
    ) -> VellumResult<String> {
        let base = if self.base_url.ends_with("/v1")
            || self.base_url.ends_with("/chat/completions")
            || self.base_url.contains("/v1/")
        {
            self.base_url.clone()
        } else {
            format!("{}/v1", self.base_url)
        };
        let endpoint = if base.ends_with("/chat/completions") {
            base
        } else {
            format!("{base}/chat/completions")
        };

        let model = self.effective_model_opt().unwrap_or(match self.backend {
            AiBackendKind::OpenAiHttp => "gpt-4o-mini",
            _ => "qwen2.5:14b",
        });

        let mut messages = Vec::new();
        if !system_prompt.trim().is_empty() {
            messages.push(json!({ "role": "system", "content": system_prompt }));
        }
        messages.push(json!({ "role": "user", "content": user_prompt }));

        let payload = json!({
            "model": model,
            "messages": messages,
            "temperature": self.temperature,
            "stream": false
        });

        let client = reqwest::blocking::Client::builder()
            .timeout(self.timeout)
            .build()
            .map_err(|e| VellumError::Plugin(e.to_string()))?;

        let mut req = client.post(&endpoint).json(&payload);
        if !self.api_key.is_empty() {
            req = req.bearer_auth(&self.api_key);
        }

        let resp = req.send().map_err(|e| VellumError::Plugin(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(VellumError::Plugin(format!(
                "Erreur appel LLM HTTP {}",
                resp.status()
            )));
        }

        let body: Value = resp
            .json()
            .map_err(|e| VellumError::Plugin(e.to_string()))?;

        if let Some(content) = body
            .get("choices")
            .and_then(|c| c.as_array())
            .and_then(|arr| arr.first())
            .and_then(|first| {
                first
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(|c| c.as_str())
                    .or_else(|| first.get("text").and_then(|t| t.as_str()))
            })
        {
            return Ok(clean_model_artifacts(content));
        }

        if let Some(resp_str) = body.get("response").and_then(|r| r.as_str()) {
            return Ok(clean_model_artifacts(resp_str));
        }

        Err(VellumError::Plugin(
            "Format de réponse LLM inattendu".to_string(),
        ))
    }

    pub fn test_connection(&self) -> bool {
        if self.backend.is_cli() {
            return self
                .generate_completion("", "Réponds uniquement par le mot OK.")
                .is_ok_and(|s| !s.trim().is_empty());
        }

        let base = if self.base_url.ends_with("/v1") {
            self.base_url.clone()
        } else if self.base_url.ends_with("/chat/completions") {
            self.base_url
                .trim_end_matches("/chat/completions")
                .to_string()
        } else {
            format!("{}/v1", self.base_url)
        };
        let models_url = format!("{base}/models");

        let Ok(client) = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(4))
            .build()
        else {
            return false;
        };

        let mut req = client.get(&models_url);
        if !self.api_key.is_empty() {
            req = req.bearer_auth(&self.api_key);
        }

        match req.send() {
            Ok(res) if res.status().is_success() => true,
            _ => match self.generate_completion("", "Bonjour ! Réponds par le seul mot OK.") {
                Ok(s) => !s.trim().is_empty(),
                Err(e) => {
                    warn!(
                        "Test de connexion LLM échoué vers {} : {}",
                        self.base_url, e
                    );
                    false
                }
            },
        }
    }

    /// Liste les modèles disponibles pour ce moteur sous forme `(identifiant, libellé)`.
    /// Interroge `agy models` pour Antigravity, `/models` pour les API HTTP, ou retourne les
    /// alias courants pour Claude / Gemini CLI.
    pub fn list_available_models(&self) -> VellumResult<Vec<(String, String)>> {
        match self.backend {
            AiBackendKind::AgyCli => {
                let bin_path = self.effective_cli_path().ok_or_else(|| {
                    VellumError::Plugin("Exécutable 'agy' introuvable.".to_string())
                })?;
                let work_dir = safe_cli_work_dir();
                let mut cmd = Command::new(&bin_path);
                cmd.env("PATH", enriched_cli_path_env())
                    .env("TMPDIR", &work_dir)
                    .env("NO_COLOR", "1")
                    .current_dir(&work_dir)
                    .arg("models");
                let raw =
                    run_command_with_timeout(&mut cmd, None, Duration::from_secs(20), &bin_path)?;
                Ok(parse_agy_models_output(&raw))
            }
            AiBackendKind::ClaudeCli => Ok(vec![
                (
                    "sonnet".to_string(),
                    "Claude Sonnet (alias récent)".to_string(),
                ),
                ("opus".to_string(), "Claude Opus (alias récent)".to_string()),
                ("haiku".to_string(), "Claude Haiku (rapide)".to_string()),
            ]),
            AiBackendKind::GeminiCli => Ok(vec![
                ("gemini-2.5-pro".to_string(), "Gemini 2.5 Pro".to_string()),
                (
                    "gemini-2.5-flash".to_string(),
                    "Gemini 2.5 Flash".to_string(),
                ),
            ]),
            AiBackendKind::CustomCli => Ok(Vec::new()),
            AiBackendKind::OllamaHttp | AiBackendKind::OpenAiHttp => {
                let base = if self.base_url.ends_with("/v1") {
                    self.base_url.clone()
                } else if self.base_url.ends_with("/chat/completions") {
                    self.base_url
                        .trim_end_matches("/chat/completions")
                        .to_string()
                } else {
                    format!("{}/v1", self.base_url)
                };
                let models_url = format!("{base}/models");
                let client = reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(6))
                    .build()
                    .map_err(|e| VellumError::Plugin(e.to_string()))?;
                let mut req = client.get(&models_url);
                if !self.api_key.is_empty() {
                    req = req.bearer_auth(&self.api_key);
                }
                let resp = req.send().map_err(|e| VellumError::Plugin(e.to_string()))?;
                if !resp.status().is_success() {
                    return Err(VellumError::Plugin(format!(
                        "Impossible de lister les modèles (HTTP {})",
                        resp.status()
                    )));
                }
                let body: Value = resp
                    .json()
                    .map_err(|e| VellumError::Plugin(e.to_string()))?;
                let mut models = Vec::new();
                if let Some(arr) = body.get("data").and_then(|v| v.as_array()) {
                    for item in arr {
                        if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                            models.push((id.to_string(), id.to_string()));
                        }
                    }
                } else if let Some(arr) = body.get("models").and_then(|v| v.as_array()) {
                    for item in arr {
                        if let Some(name) = item.get("name").and_then(|v| v.as_str()) {
                            models.push((name.to_string(), name.to_string()));
                        }
                    }
                }
                models.sort_by(|a, b| a.0.cmp(&b.0));
                Ok(models)
            }
        }
    }
}

/// Analyse la sortie texte de `agy models` (`id   Libellé`) en filtrant les séquences de spinner.
pub fn parse_agy_models_output(raw: &str) -> Vec<(String, String)> {
    let mut models = Vec::new();
    for segment in raw.split(['\n', '\r']) {
        let line = segment.trim();
        if line.is_empty() || line.contains("Fetching available models") {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let Some(id) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        if !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            continue;
        }
        let label = parts
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        if !models.iter().any(|(existing, _)| existing == id) {
            models.push((id.to_string(), label.to_string()));
        }
    }
    models
}

fn run_command_with_timeout(
    cmd: &mut Command,
    stdin_payload: Option<&str>,
    timeout: Duration,
    bin_path: &Path,
) -> VellumResult<String> {
    cmd.stdin(if stdin_payload.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        VellumError::Plugin(format!(
            "Impossible de lancer le CLI IA ({}) : {e}",
            bin_path.display()
        ))
    })?;

    if let Some(payload) = stdin_payload {
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(payload.as_bytes())
                .map_err(|e| VellumError::Plugin(format!("Erreur écriture stdin CLI IA : {e}")))?;
        }
    }

    let mut stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| VellumError::Plugin("Tube stdout CLI IA indisponible".to_string()))?;
    let mut stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| VellumError::Plugin("Tube stderr CLI IA indisponible".to_string()))?;

    let stdout_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut buf);
        buf
    });
    let stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut buf);
        buf
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(VellumError::Plugin(format!(
                        "Délai d'attente dépassé ({}s) pour le CLI IA ({})",
                        timeout.as_secs(),
                        bin_path.display()
                    )));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(VellumError::Plugin(format!(
                    "Erreur d'attente du CLI IA : {e}"
                )));
            }
        }
    };

    let stdout_bytes = stdout_handle.join().unwrap_or_default();
    let stderr_bytes = stderr_handle.join().unwrap_or_default();
    let stdout_str = String::from_utf8_lossy(&stdout_bytes);
    let stderr_str = String::from_utf8_lossy(&stderr_bytes);

    if !status.success() {
        let detail = if !stderr_str.trim().is_empty() {
            stderr_str.trim().to_string()
        } else if !stdout_str.trim().is_empty() {
            stdout_str.trim().to_string()
        } else {
            format!("code de sortie {status}")
        };
        return Err(VellumError::Plugin(format!("Erreur CLI IA : {detail}")));
    }

    let cleaned = clean_model_artifacts(&stdout_str);
    if cleaned.is_empty() && !stderr_str.trim().is_empty() {
        return Err(VellumError::Plugin(format!(
            "Réponse CLI IA vide ({})",
            stderr_str.trim()
        )));
    }
    Ok(cleaned)
}

/// Extrait le premier objet JSON équilibré `{ ... }` d'une réponse texte de LLM ou CLI.
pub fn extract_json_object(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let mut start = None;
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;

    for (idx, &b) in bytes.iter().enumerate() {
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }

        match b {
            b'"' if start.is_some() => in_str = true,
            b'{' => {
                if start.is_none() {
                    start = Some(idx);
                }
                depth += 1;
            }
            b'}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    if let Some(s) = start {
                        return text.get(s..=idx);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

pub fn clean_model_artifacts(text: &str) -> String {
    static ANSI_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"\x1b\[[0-9;]*[a-zA-Z]").expect("valid ansi regex")
    });
    static THOUGHT_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?s)<\|channel\|>thought.*?$").expect("valid thought regex")
    });
    static FINAL_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?s)<\|channel\|>final.*?$").expect("valid final regex")
    });
    static ASSISTANT_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?s)<\|channel\|>assistant.*?$").expect("valid assistant regex")
    });
    static THINKING_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?is)^\s*Thinking Process:.*?\n\n").expect("valid thinking regex")
    });
    static FENCE_START_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"^```[a-zA-Z]*\s*").expect("valid fence start regex")
    });

    let mut s = ANSI_RE.replace_all(text, "").to_string();

    if let Some((_, last)) = s.rsplit_once("<channel|>") {
        s = last.to_string();
    }

    s = THOUGHT_RE.replace_all(&s, "").to_string();
    s = FINAL_RE.replace_all(&s, "").to_string();
    s = ASSISTANT_RE.replace_all(&s, "").to_string();
    s = THINKING_RE.replace_all(&s, "").to_string();
    s = s
        .replace("<|channel|>", "")
        .replace("<start_of_turn>", "")
        .replace("</start_of_turn>", "")
        .replace("<end_of_turn>", "");

    let trimmed = s.trim();
    if trimmed.starts_with("```") && trimmed.ends_with("```") {
        let without_start = FENCE_START_RE.replace(trimmed, "");
        return without_start.trim_end_matches("```").trim().to_string();
    }

    trimmed.to_string()
}

pub fn parse_numbered_response(response: &str, expected_count: usize) -> Vec<String> {
    static NUMBERED_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?m)^\s*\[(\d+)\]\s*(.*)$").expect("valid numbered line regex")
    });
    let re = &*NUMBERED_RE;
    let mut map = std::collections::BTreeMap::new();
    let mut current_idx = None;
    let mut current_text = String::new();

    for line in response.lines() {
        if let Some(caps) = re.captures(line) {
            if let Some(idx) = current_idx {
                map.insert(idx, current_text.trim().to_string());
                current_text.clear();
            }
            if let Ok(num) = caps[1].parse::<usize>() {
                current_idx = Some(num);
                current_text.push_str(&caps[2]);
            }
        } else if current_idx.is_some() {
            if !current_text.is_empty() {
                current_text.push('\n');
            }
            current_text.push_str(line);
        }
    }
    if let Some(idx) = current_idx {
        map.insert(idx, current_text.trim().to_string());
    }

    let mut result = Vec::with_capacity(expected_count);
    for i in 1..=expected_count {
        if let Some(text) = map.get(&i) {
            result.push(text.clone());
        } else {
            result.push(String::new());
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_valid_work_dir_survives_deleted_or_ephemeral_tmpdir() {
        let missing = Path::new("/nonexistent/deleted-tmpdir-12345");
        let resolved = resolve_valid_work_dir(Some(missing));
        assert!(resolved.is_dir(), "expected valid dir, got {resolved:?}");

        let ephemeral = Path::new("/tmp/oacp-501/ephemeral/run-abc");
        let resolved_ephemeral = resolve_valid_work_dir(Some(ephemeral));
        assert!(resolved_ephemeral.is_dir());
        assert!(!resolved_ephemeral.to_string_lossy().contains("/oacp-"));
    }

    #[test]
    fn test_parse_agy_models_output_filters_spinner_and_extracts_labels() {
        let raw = "\r⠋ Fetching available models...\r⠙ Fetching available models...\ngemini-4-neon-low    Gemini Neon (Low)\ngemini-4-hydrogen-low    Gemini Hydrogen (Low)\nclaude-sonnet-5-5-medium   Claude Sonnet 5.5 (Medium)\n";
        let models = parse_agy_models_output(raw);
        assert_eq!(
            models,
            vec![
                (
                    "gemini-4-neon-low".to_string(),
                    "Gemini Neon (Low)".to_string(),
                ),
                (
                    "gemini-4-hydrogen-low".to_string(),
                    "Gemini Hydrogen (Low)".to_string(),
                ),
                (
                    "claude-sonnet-5-5-medium".to_string(),
                    "Claude Sonnet 5.5 (Medium)".to_string(),
                ),
            ]
        );
    }
}
