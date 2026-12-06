use anyhow::Result;
use phantom_proto::{GameProfile, MultipathStrategy};
use serde::{Deserialize, Serialize};
use std::path::Path;

const EMBEDDED_GAMES_JSON: &str = include_str!("../../../data/games.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameDbEntry {
    pub id: String,
    pub name: String,
    pub executables: Vec<String>,
    pub default_ports: Vec<String>,
    pub traffic_class: String,
    pub multipath_strategy: MultipathStrategy,
    pub steam_app_id: Option<String>,
    pub epic_app_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameDbFile {
    pub schema_version: u32,
    pub updated_at: String,
    pub games: Vec<GameDbEntry>,
}

pub struct GameDatabase {
    pub entries: Vec<GameDbEntry>,
}

impl GameDatabase {
    pub fn load(external_path: Option<&Path>) -> Result<Self> {
        let json_str = if let Some(path) = external_path {
            if path.exists() {
                std::fs::read_to_string(path)?
            } else {
                EMBEDDED_GAMES_JSON.to_string()
            }
        } else {
            EMBEDDED_GAMES_JSON.to_string()
        };

        let parsed: GameDbFile = serde_json::from_str(&json_str)?;
        Ok(Self {
            entries: parsed.games,
        })
    }

    pub fn to_profiles(&self) -> Vec<GameProfile> {
        self.entries
            .iter()
            .map(|e| GameProfile {
                id: e.id.clone(),
                name: e.name.clone(),
                executables: e.executables.clone(),
                default_ports: e.default_ports.clone(),
                traffic_class: e.traffic_class.clone(),
                preferred_region: None,
                multipath_strategy: e.multipath_strategy,
                auto_optimize: true,
                is_installed: false,
                is_running: false,
                install_path: None,
                last_played: None,
                custom_added: false,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_db_contains_all_14_games() {
        let db = GameDatabase::load(None).unwrap();
        assert!(db.entries.len() >= 14);
        let names: Vec<&str> = db.entries.iter().map(|g| g.name.as_str()).collect();
        for required in [
            "Fortnite",
            "Valorant",
            "Counter-Strike 2",
            "Roblox",
            "Minecraft",
            "Apex Legends",
            "Rocket League",
            "Overwatch 2",
            "League of Legends",
            "GTA V",
            "Call of Duty",
            "Rainbow Six Siege",
            "PUBG",
            "Warzone",
        ] {
            assert!(names.contains(&required), "Missing game: {}", required);
        }
    }
}
