#![feature(lazy_cell)]

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{LazyLock, Mutex, RwLock},
};

use log::{info, warn};
use semver::Version;
use skyline::nn;
use skyline_config::*;
use smash_arc::{Hash40, Region};

use crate::utils::env::get_arcropolis_version;

mod utils;

pub static GLOBAL_CONFIG: LazyLock<Mutex<StorageHolder<ArcStorage>>> = LazyLock::new(|| {
    let mut storage = StorageHolder::new(ArcStorage::new());
    let version: Result<Version, _> = storage.get_field("version");

    if let Ok(config_version) = version {
        let curr_version = get_arcropolis_version();

        // Check if the configuration is from a previous version
        if curr_version > config_version {
            // TODO: Code to perform changes for each version
            if Version::new(3, 2, 0) > config_version {
                let mut default_workspace = HashMap::<&str, &str>::new();
                default_workspace.insert("Default", "presets");
                storage.set_field_json("workspace_list", &default_workspace).unwrap();
                storage.set_field("workspace", "Default").unwrap();
            }
            // Update the version in the config
            storage.set_field("version", get_arcropolis_version().to_string()).unwrap();
        }
    } else {
        // Version file does not exist
        generate_default_config(&mut storage)
            .unwrap_or_else(|err| panic!("ARCropolis encountered an error when generating the default configuration: {}", err));
    }

    Mutex::new(storage)
});

fn generate_default_config<CS: ConfigStorage>(storage: &mut StorageHolder<CS>) -> Result<(), ConfigError> {
    info!("Populating ConfigStorage with default values.");

    // Just so we don't keep outdated fields.
    match storage.read_dir() {
        Ok(entries) => {
            for entry in entries.flatten() {
                if let Err(err) = std::fs::remove_file(entry.path()) {
                    warn!("Could not remove outdated config entry '{}': {}", entry.path().display(), err);
                }
            }
            storage.flush();
        },
        Err(err) => warn!("Could not list the config storage, assuming it is empty: {}", err),
    }

    storage.set_field("version", get_arcropolis_version().to_string())?;
    storage.set_field("logging_level", "Warn")?;
    storage.set_flag("auto_update", true)?;
    storage.set_field_json("presets", &HashSet::<Hash40>::new())?;

    let mut default_workspace = HashMap::<&str, &str>::new();
    default_workspace.insert("Default", "presets");

    storage.set_field_json("workspace_list", &default_workspace)?;
    storage.set_flag("arcadia_help_entry", true)?;
    storage.set_field("workspace", "Default")
}

pub fn auto_update_enabled() -> bool {
    GLOBAL_CONFIG.lock().unwrap().get_flag("auto_update")
}

pub fn debug_enabled() -> bool {
    GLOBAL_CONFIG.lock().unwrap().get_flag("debug")
}

pub fn beta_updates() -> bool {
    GLOBAL_CONFIG.lock().unwrap().get_flag("beta_updates")
}

pub fn skip_cutscene() -> bool {
    GLOBAL_CONFIG.lock().unwrap().get_flag("skip_cutscene")
}

pub fn skip_title_scene() -> bool {
    GLOBAL_CONFIG.lock().unwrap().get_flag("skip_title_scene")
}

pub static REGION: RwLock<Region> = RwLock::new(Region::UsEnglish);

pub fn region() -> Region {
    *REGION.read().unwrap()
}

pub fn logger_level() -> String {
    let level: String = GLOBAL_CONFIG
        .lock()
        .unwrap()
        .get_field("logging_level")
        .unwrap_or_else(|_| String::from("Warn"));
    level
}

pub fn file_logging_enabled() -> bool {
    GLOBAL_CONFIG.lock().unwrap().get_flag("log_to_file")
}

pub fn legacy_discovery() -> bool {
    GLOBAL_CONFIG.lock().unwrap().get_flag("legacy_discovery")
}

pub fn use_folder_name() -> bool {
    GLOBAL_CONFIG.lock().unwrap().get_flag("use_folder_name")
}

pub fn set_mod_cache(cache: &HashSet<Hash40>) -> Result<(), ConfigError> {
    GLOBAL_CONFIG.lock().unwrap().set_field_json("mod_cache", &cache)
}

pub fn get_mod_cache() -> Result<HashSet<Hash40>, ConfigError> {
    GLOBAL_CONFIG.lock().unwrap().get_field_json("mod_cache")
}

pub mod workspaces {
    use super::*;
    use std::collections::HashMap;

    use skyline_config::ConfigError;
    use thiserror::Error;

    #[derive(Debug, Error)]
    pub enum WorkspaceError {
        #[error("a configuration error happened: {0}")]
        ConfigError(#[from] ConfigError),
        #[error("a workspace with this name already exists")]
        AlreadyExists,
        #[error("failed to find workspace with name: {0}")]
        MissingWorkspace(String),
        #[error("the Default workspace cannot be deleted")]
        CannotDeleteDefault,
    }

    pub fn get_list() -> Result<HashMap<String, String>, WorkspaceError> {
        GLOBAL_CONFIG
            .lock()
            .unwrap()
            .get_field_json("workspace_list")
            .map_err(WorkspaceError::ConfigError)
    }

    pub fn create_new_workspace(name: String) -> Result<(), WorkspaceError> {
        let mut list = get_list()?;

        if let std::collections::hash_map::Entry::Vacant(e) = list.entry(name.clone()) {
            e.insert(name.clone());
            let mut storage = GLOBAL_CONFIG.lock().unwrap();
            storage.set_field_json(&name, &HashSet::<Hash40>::new())?;
            storage.set_field_json("workspace_list", &list)?;
            Ok(())
        } else {
            Err(WorkspaceError::AlreadyExists)
        }
    }

    pub fn set_active_workspace(name: String) -> Result<(), WorkspaceError> {
        let workspace_list = get_list()?;
        // Make sure the workspace actually exists before setting it
        if workspace_list.contains_key(&name) {
            // If we couldn't write the new active workspace, return an error
            GLOBAL_CONFIG
                .lock()
                .unwrap()
                .set_field("workspace", name)
                .map_err(WorkspaceError::ConfigError)
        } else {
            // Couldn't find the workspace in our list, something is wrong
            Err(WorkspaceError::MissingWorkspace(name))
        }
    }

    pub fn get_active_workspace_name() -> Result<String, WorkspaceError> {
        GLOBAL_CONFIG.lock().unwrap().get_field("workspace").map_err(WorkspaceError::ConfigError)
    }

    pub fn get_active_workspace() -> Result<String, WorkspaceError> {
        let workspace_list = get_list()?;
        let mut storage = GLOBAL_CONFIG.lock().unwrap();
        let mut workspace_name: String = storage.get_field("workspace")?;
        if !workspace_list.contains_key(&workspace_name) {
            workspace_name = "Default".to_string();
            storage.set_field("workspace", &workspace_name)?;
        }
        workspace_list
            .get(&workspace_name)
            .map(|x| x.to_owned())
            .ok_or(WorkspaceError::MissingWorkspace(workspace_name))
    }

    pub fn get_workspace_by_name(name: &str) -> Result<String, WorkspaceError> {
        let workspace_list = get_list()?;
        workspace_list
            .get(name)
            .map(|x| x.to_owned())
            .ok_or(WorkspaceError::MissingWorkspace(name.to_string()))
    }

    pub fn rename_workspace(from: &str, to: &str) -> Result<(), WorkspaceError> {
        let mut workspace_list = get_list()?;
        // Remove the workspace if we find it and get back the associate preset name, but if we don't, return an error.
        let preset_name = workspace_list
            .remove(from)
            .ok_or_else(|| WorkspaceError::MissingWorkspace(from.to_string()))?;
        // Reinsert the preset name with the new workspace name
        workspace_list.insert(to.to_string(), preset_name);
        // Overwrite the list with the changes
        let mut storage = GLOBAL_CONFIG.lock().unwrap();
        storage.set_field_json("workspace_list", &workspace_list)?;

        if storage.get_field::<String>("workspace")? == from {
            storage.set_field("workspace", to)?;
        }

        Ok(())
    }

    pub fn delete_workspace(name: &str) -> Result<(), WorkspaceError> {
        if name == "Default" {
            return Err(WorkspaceError::CannotDeleteDefault);
        }

        let mut workspace_list = get_list()?;
        workspace_list.remove(name).ok_or_else(|| WorkspaceError::MissingWorkspace(name.to_string()))?;

        let mut storage = GLOBAL_CONFIG.lock().unwrap();
        storage.set_field_json("workspace_list", &workspace_list)?;

        if storage.get_field::<String>("workspace")? == name {
            storage.set_field("workspace", "Default")?;
        }

        Ok(())
    }
}

pub mod presets {
    use super::*;
    use std::collections::HashSet;

    use skyline_config::ConfigError;
    use smash_arc::Hash40;
    use thiserror::Error;

    use super::workspaces::WorkspaceError;

    #[derive(Debug, Error)]
    pub enum PresetError {
        #[error("a configuration error happened: {0}")]
        ConfigError(#[from] ConfigError),
        #[error("a workspace error happened: {0}")]
        WorkspaceError(#[from] WorkspaceError),
        #[error("failed to find the preset file for this workspace")]
        MissingPreset,
        // #[error("failed to call from_str for the desired type")]
        // FromStrErr,
    }

    pub fn get_active_preset() -> Result<HashSet<Hash40>, PresetError> {
        let preset_name = workspaces::get_active_workspace()?;
        read_preset(&preset_name)
    }

    pub fn get_preset(workspace_name: &str) -> Result<HashSet<Hash40>, PresetError> {
        let preset_name = workspaces::get_workspace_by_name(workspace_name)?;
        read_preset(&preset_name)
    }

    fn read_preset(preset_name: &str) -> Result<HashSet<Hash40>, PresetError> {
        match GLOBAL_CONFIG.lock().unwrap().get_field_json(preset_name) {
            Ok(preset) => Ok(preset),
            Err(ConfigError::FieldMissing) => Ok(HashSet::new()),
            Err(err) => Err(PresetError::ConfigError(err)),
        }
    }

    pub fn replace_preset(workspace_name: &str, preset: &HashSet<Hash40>) -> Result<(), PresetError> {
        let preset_name = workspaces::get_workspace_by_name(workspace_name)?;
        GLOBAL_CONFIG
            .lock()
            .unwrap()
            .set_field_json(preset_name, preset)
            .map_err(PresetError::ConfigError)
    }

    pub fn replace_active_preset(preset: &HashSet<Hash40>) -> Result<(), PresetError> {
        let preset_name = workspaces::get_active_workspace()?;
        GLOBAL_CONFIG
            .lock()
            .unwrap()
            .set_field_json(preset_name, preset)
            .map_err(PresetError::ConfigError)
    }
}

pub struct ArcStorage(std::path::PathBuf);

impl ArcStorage {
    pub fn new() -> Self {
        unsafe {
            nn::account::Initialize();
        }

        // This provides a UserHandle and sets the User in a Open state to be used.
        let handle = nn::account::try_open_preselected_user().expect("TryOpenPreselectedUser should open the current user");
        // Obtain the UID for this user
        let uid = nn::account::get_user_id(&handle).expect("GetUserId should return a valid Uid");

        nn::account::close_user(handle);

        let path = PathBuf::from(uid.id[0].to_string()).join(uid.id[1].to_string());

        Self(path)
    }
}

impl ConfigStorage for ArcStorage {
    fn initialize(&self) -> Result<(), ConfigError> {
        // TODO: Check if the SD is mounted or something
        // Just fucking make them manually man I'm so tired
        for dir in ["sd:/ultimate", "sd:/ultimate/arcropolis", "sd:/ultimate/arcropolis/config"] {
            let _ = std::fs::create_dir(dir);
        }

        let mut current = self.root_path();

        for component in self.0.components() {
            current.push(component);
            let _ = std::fs::create_dir(&current);
        }

        if !current.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("could not create the config directory '{}'", current.display()),
            )
            .into());
        }

        Ok(())
    }

    fn root_path(&self) -> PathBuf {
        PathBuf::from("sd:/ultimate/arcropolis/config/")
    }

    fn storage_path(&self) -> PathBuf {
        self.root_path().join(&self.0)
    }
}
