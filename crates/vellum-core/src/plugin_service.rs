use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use vellum_domain::ParamStore;
use vellum_domain::{
    BookConverterPlugin, BookFormatPlugin, BookTransformationPlugin, ConfigField, DeviceSyncPlugin,
    LibraryPlugin, MetadataEnricherPlugin, PluginDescriptor, TestResult, VellumError, VellumResult,
};
use vellum_plugins::{
    built_in_converter_plugins, built_in_device_plugins, built_in_format_plugins,
    cleaner::OceanOfPdfCleanerPlugin,
    enricher::{ComicVineEnricherPlugin, GoogleBooksEnricherPlugin, HardcoverEnricherPlugin},
    translator::EpubTranslatorPlugin,
    ExternalPluginLoader,
};

#[derive(Clone)]
pub struct PluginService {
    param_repo: Arc<dyn ParamStore>,
    /// When set, `password` config fields (API keys) live in the OS keychain instead of SQLite.
    secret_store: Option<crate::SecretStore>,
    external_loader: Arc<ExternalPluginLoader>,
    plugins: Arc<RwLock<Vec<LibraryPlugin>>>,
}

const SECRET_FIELD_TYPE: &str = "password";

impl PluginService {
    pub fn new(param_repo: impl ParamStore + 'static, external_dir: Option<PathBuf>) -> Self {
        let dir = external_dir.unwrap_or_else(ExternalPluginLoader::default_plugins_dir);
        let external_loader = Arc::new(ExternalPluginLoader::new(dir));
        let service = Self {
            param_repo: Arc::new(param_repo),
            secret_store: None,
            external_loader,
            plugins: Arc::new(RwLock::new(Vec::new())),
        };
        service.reload_all_plugins();
        service
    }

    /// Stores `password` config fields (API keys) in `store` instead of the SQLite params table.
    pub fn with_secret_store(mut self, store: crate::SecretStore) -> Self {
        self.secret_store = Some(store);
        self
    }

    /// Reads a secret config field, migrating any plain-text value left in SQLite to the keychain.
    fn read_secret_field(&self, store: &crate::SecretStore, db_key: &str) -> Option<String> {
        let legacy = self
            .param_repo
            .get_value(db_key)
            .ok()
            .flatten()
            .filter(|v| !v.trim().is_empty());
        if let Some(value) = legacy {
            match store.set_secret(db_key, &value) {
                Ok(()) => {
                    if let Err(e) = self.param_repo.set_value(db_key, "") {
                        tracing::warn!("Impossible d'effacer {db_key} de la base: {e}");
                    }
                }
                Err(e) => tracing::warn!("Impossible de migrer {db_key} vers le trousseau: {e}"),
            }
            return Some(value);
        }
        store.get_secret(db_key)
    }

    pub fn reload_all_plugins(&self) {
        let mut all: Vec<LibraryPlugin> = Vec::new();

        for fp in built_in_format_plugins() {
            all.push(LibraryPlugin::Format(fp));
        }
        for cp in built_in_converter_plugins() {
            all.push(LibraryPlugin::Converter(cp));
        }
        for dp in built_in_device_plugins() {
            all.push(LibraryPlugin::Device(dp));
        }
        all.push(LibraryPlugin::Enricher(Arc::new(
            GoogleBooksEnricherPlugin::new(),
        )));
        all.push(LibraryPlugin::Enricher(Arc::new(
            HardcoverEnricherPlugin::new(),
        )));
        all.push(LibraryPlugin::Enricher(Arc::new(
            ComicVineEnricherPlugin::new(),
        )));
        all.push(LibraryPlugin::Transformation(Arc::new(
            OceanOfPdfCleanerPlugin::new(),
        )));
        all.push(LibraryPlugin::Transformation(Arc::new(
            EpubTranslatorPlugin::new(),
        )));

        for ext in self.external_loader.load_external_plugins() {
            all.push(ext);
        }

        if let Ok(mut guard) = self.plugins.write() {
            *guard = all;
        }
    }

    pub fn external_plugins_dir(&self) -> PathBuf {
        self.external_loader.plugins_dir().to_path_buf()
    }

    pub fn list_descriptors(&self) -> Vec<PluginDescriptor> {
        let Ok(guard) = self.plugins.read() else {
            return Vec::new();
        };
        guard.iter().map(|p| p.descriptor().clone()).collect()
    }

    pub fn get_format_plugins(&self) -> Vec<Arc<dyn BookFormatPlugin>> {
        let Ok(guard) = self.plugins.read() else {
            return Vec::new();
        };
        guard
            .iter()
            .filter_map(|p| match p {
                LibraryPlugin::Format(fp) => Some(Arc::clone(fp)),
                _ => None,
            })
            .collect()
    }

    pub fn get_converter_plugins(&self) -> Vec<Arc<dyn BookConverterPlugin>> {
        let Ok(guard) = self.plugins.read() else {
            return Vec::new();
        };
        guard
            .iter()
            .filter_map(|p| match p {
                LibraryPlugin::Converter(cp) => Some(Arc::clone(cp)),
                _ => None,
            })
            .collect()
    }

    pub fn get_enricher_plugins(&self) -> Vec<Arc<dyn MetadataEnricherPlugin>> {
        let Ok(guard) = self.plugins.read() else {
            return Vec::new();
        };
        guard
            .iter()
            .filter_map(|p| match p {
                LibraryPlugin::Enricher(ep) => Some(Arc::clone(ep)),
                _ => None,
            })
            .collect()
    }

    pub fn get_transformation_plugins(&self) -> Vec<Arc<dyn BookTransformationPlugin>> {
        let Ok(guard) = self.plugins.read() else {
            return Vec::new();
        };
        guard
            .iter()
            .filter_map(|p| match p {
                LibraryPlugin::Transformation(tp) => Some(Arc::clone(tp)),
                _ => None,
            })
            .collect()
    }

    pub fn get_device_plugins(&self) -> Vec<Arc<dyn DeviceSyncPlugin>> {
        let Ok(guard) = self.plugins.read() else {
            return Vec::new();
        };
        guard
            .iter()
            .filter_map(|p| match p {
                LibraryPlugin::Device(dp) => Some(Arc::clone(dp)),
                _ => None,
            })
            .collect()
    }

    pub fn find_device_plugin(&self, plugin_id: &str) -> Option<Arc<dyn DeviceSyncPlugin>> {
        self.get_device_plugins()
            .into_iter()
            .find(|p| p.descriptor().id == plugin_id)
    }

    pub fn find_format_plugin_for_extension(
        &self,
        extension: &str,
    ) -> Option<Arc<dyn BookFormatPlugin>> {
        let ext_lower = extension.trim_start_matches('.').to_lowercase();
        self.get_format_plugins().into_iter().find(|p| {
            p.supported_extensions()
                .iter()
                .any(|e| e.eq_ignore_ascii_case(&ext_lower))
        })
    }

    pub fn find_transformation_plugin(
        &self,
        plugin_id: &str,
    ) -> Option<Arc<dyn BookTransformationPlugin>> {
        self.get_transformation_plugins()
            .into_iter()
            .find(|p| p.descriptor().id == plugin_id)
    }

    pub fn find_enricher_plugin(&self, plugin_id: &str) -> Option<Arc<dyn MetadataEnricherPlugin>> {
        self.get_enricher_plugins()
            .into_iter()
            .find(|p| p.descriptor().id == plugin_id)
    }

    pub fn get_plugin_config(
        &self,
        plugin_id: &str,
    ) -> VellumResult<HashMap<String, serde_json::Value>> {
        let mut map = HashMap::new();
        let descriptors = self.list_descriptors();
        let schema: Vec<ConfigField> = descriptors
            .into_iter()
            .find(|d| d.id == plugin_id)
            .map(|d| d.config_schema)
            .unwrap_or_default();

        for field in schema {
            let db_key = format!("plugin.{plugin_id}.{}", field.key);
            if let Some(store) = self
                .secret_store
                .as_ref()
                .filter(|_| field.field_type == SECRET_FIELD_TYPE)
            {
                let value = self.read_secret_field(store, &db_key);
                map.insert(
                    field.key,
                    value
                        .map(serde_json::Value::String)
                        .unwrap_or(field.default_value),
                );
                continue;
            }
            if let Some(val) = self.param_repo.get_value(&db_key)? {
                let parsed: serde_json::Value =
                    serde_json::from_str(&val).unwrap_or(serde_json::Value::String(val));
                map.insert(field.key, parsed);
            } else {
                map.insert(field.key, field.default_value);
            }
        }
        Ok(map)
    }

    pub fn save_plugin_config(
        &self,
        plugin_id: &str,
        config: &HashMap<String, serde_json::Value>,
    ) -> VellumResult<()> {
        let secret_keys: Vec<String> = self
            .list_descriptors()
            .into_iter()
            .find(|d| d.id == plugin_id)
            .map(|d| {
                d.config_schema
                    .into_iter()
                    .filter(|f| f.field_type == SECRET_FIELD_TYPE)
                    .map(|f| f.key)
                    .collect()
            })
            .unwrap_or_default();
        for (k, v) in config {
            let db_key = format!("plugin.{plugin_id}.{k}");
            let val_str = match v {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            if let Some(store) = self
                .secret_store
                .as_ref()
                .filter(|_| secret_keys.contains(k))
            {
                store.set_secret(&db_key, &val_str)?;
                self.param_repo.set_value(&db_key, "")?;
                continue;
            }
            self.param_repo.set_value(&db_key, &val_str)?;
        }
        Ok(())
    }

    pub fn test_plugin(
        &self,
        plugin_id: &str,
        override_config: Option<&HashMap<String, serde_json::Value>>,
    ) -> VellumResult<TestResult> {
        let mut config = self.get_plugin_config(plugin_id)?;
        if let Some(overrides) = override_config {
            for (k, v) in overrides {
                config.insert(k.clone(), v.clone());
            }
        }

        let guard = self
            .plugins
            .read()
            .map_err(|e| VellumError::Plugin(format!("Plugin lock poisoned: {e}")))?;
        let plugin = guard
            .iter()
            .find(|p| p.descriptor().id == plugin_id)
            .ok_or_else(|| VellumError::NotFound(format!("Plugin '{plugin_id}' not found")))?;

        Ok(plugin.test_plugin(&config))
    }

    pub fn is_plugin_enabled(&self, plugin_id: &str) -> bool {
        let key = format!("plugin.{plugin_id}.enabled");
        self.param_repo
            .get_value(&key)
            .ok()
            .flatten()
            .and_then(|v| v.parse::<bool>().ok())
            .unwrap_or(true)
    }

    pub fn run_import_enrichers(
        &self,
        book_file: Option<&std::path::Path>,
        current_metadata: HashMap<String, serde_json::Value>,
    ) -> HashMap<String, serde_json::Value> {
        let mut meta = current_metadata;
        for enricher in self.get_enricher_plugins() {
            let id = enricher.descriptor().id.clone();
            if !self.is_plugin_enabled(&id) {
                continue;
            }
            let config = self.get_plugin_config(&id).unwrap_or_default();
            let dummy_path = std::path::PathBuf::from("book");
            let file_ref = book_file.unwrap_or(&dummy_path);
            meta = enricher.enrich_metadata(file_ref, meta, &config);
        }
        meta
    }
}

#[cfg(test)]
mod port_tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use vellum_domain::Param;

    /// In-memory `ParamStore`: services depend on the port, not on SQLite.
    #[derive(Default)]
    struct MemoryParams(Mutex<HashMap<String, String>>);

    impl ParamStore for MemoryParams {
        fn get_value(&self, key: &str) -> VellumResult<Option<String>> {
            Ok(self.0.lock().expect("lock").get(key).cloned())
        }
        fn set_value(&self, key: &str, value: &str) -> VellumResult<()> {
            self.0
                .lock()
                .expect("lock")
                .insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn find_by_plugin_id_and_key(&self, _: &str, _: &str) -> VellumResult<Option<Param>> {
            Ok(None)
        }
        fn save(&self, param: &Param) -> VellumResult<Param> {
            Ok(param.clone())
        }
    }

    #[test]
    fn test_plugin_config_round_trip_on_in_memory_store() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let plugins = PluginService::new(MemoryParams::default(), Some(dir.path().to_path_buf()));
        assert!(plugins.is_plugin_enabled("kobo-sync"));

        let mut cfg = HashMap::new();
        cfg.insert("enabled".to_string(), serde_json::json!(false));
        plugins.save_plugin_config("kobo-sync", &cfg).expect("save");
        assert!(!plugins.is_plugin_enabled("kobo-sync"));
    }
}
