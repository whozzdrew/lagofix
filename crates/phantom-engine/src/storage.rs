use anyhow::Result;
use chrono::{DateTime, Utc};
use phantom_proto::{EngineSettings, MultipathStrategy, OptimizationMode, OptimizationNode, SessionRecord};
use rusqlite::{params, Connection};
use std::path::Path;
use std::sync::Mutex;

pub struct Storage {
    conn: Mutex<Connection>,
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let storage = Self {
            conn: Mutex::new(conn),
        };
        storage.migrate()?;
        Ok(storage)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let storage = Self {
            conn: Mutex::new(conn),
        };
        storage.migrate()?;
        Ok(storage)
    }

    fn migrate(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS nodes (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                region TEXT NOT NULL,
                country TEXT NOT NULL,
                host TEXT NOT NULL,
                port INTEGER NOT NULL,
                public_key_b64 TEXT NOT NULL,
                capacity INTEGER NOT NULL DEFAULT 1024,
                community_node INTEGER NOT NULL DEFAULT 1
            );

            CREATE TABLE IF NOT EXISTS game_profiles (
                game_id TEXT PRIMARY KEY,
                preferred_region TEXT,
                multipath_strategy TEXT NOT NULL,
                auto_optimize INTEGER NOT NULL DEFAULT 1,
                last_played TEXT
            );

            CREATE TABLE IF NOT EXISTS custom_games (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                executables_json TEXT NOT NULL,
                ports_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                started_at TEXT NOT NULL,
                ended_at TEXT,
                game_name TEXT NOT NULL,
                mode TEXT NOT NULL,
                node_name TEXT,
                baseline_rtt_ms REAL NOT NULL,
                optimized_rtt_ms REAL NOT NULL,
                avg_jitter_ms REAL NOT NULL,
                packet_loss_pct REAL NOT NULL,
                route_switches INTEGER NOT NULL
            );
            "#,
        )?;
        Ok(())
    }

    pub fn load_settings(&self) -> Result<EngineSettings> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT value FROM settings WHERE key = 'engine_settings'")?;
        let mut rows = stmt.query([])?;
        if let Some(row) = rows.next()? {
            let json: String = row.get(0)?;
            let settings: EngineSettings = serde_json::from_str(&json)?;
            return Ok(settings);
        }
        Ok(EngineSettings::default())
    }

    pub fn save_settings(&self, settings: &EngineSettings) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let json = serde_json::to_string(settings)?;
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('engine_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json],
        )?;
        Ok(())
    }

    pub fn load_kv(&self, key: &str) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT value FROM settings WHERE key = ?1")?;
        let mut rows = stmt.query(params![key])?;
        if let Some(row) = rows.next()? {
            return Ok(Some(row.get(0)?));
        }
        Ok(None)
    }

    pub fn save_kv(&self, key: &str, value: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn list_nodes(&self) -> Result<Vec<OptimizationNode>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, region, country, host, port, public_key_b64, capacity, community_node FROM nodes",
        )?;
        let iter = stmt.query_map([], |row| {
            Ok(OptimizationNode {
                id: row.get(0)?,
                name: row.get(1)?,
                region: row.get(2)?,
                country: row.get(3)?,
                host: row.get(4)?,
                port: row.get::<_, i64>(5)? as u16,
                public_key_b64: row.get(6)?,
                rtt_ms: None,
                jitter_ms: None,
                packet_loss_pct: None,
                load_pct: 0,
                active_sessions: 0,
                capacity: row.get::<_, i64>(7)? as u16,
                healthy: false,
                community_node: row.get::<_, i64>(8)? != 0,
            })
        })?;
        let mut out = Vec::new();
        for item in iter {
            out.push(item?);
        }
        Ok(out)
    }

    pub fn upsert_node(&self, node: &OptimizationNode) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO nodes (id, name, region, country, host, port, public_key_b64, capacity, community_node)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               region = excluded.region,
               country = excluded.country,
               host = excluded.host,
               port = excluded.port,
               public_key_b64 = excluded.public_key_b64,
               capacity = excluded.capacity,
               community_node = excluded.community_node",
            params![
                node.id,
                node.name,
                node.region,
                node.country,
                node.host,
                node.port as i64,
                node.public_key_b64,
                node.capacity as i64,
                if node.community_node { 1 } else { 0 }
            ],
        )?;
        Ok(())
    }

    pub fn delete_node(&self, node_id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM nodes WHERE id = ?1", params![node_id])?;
        Ok(())
    }

    pub fn save_game_profile(
        &self,
        game_id: &str,
        preferred_region: Option<&str>,
        strategy: MultipathStrategy,
        auto_optimize: bool,
        last_played: Option<DateTime<Utc>>,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let strat_json = serde_json::to_string(&strategy)?;
        let lp = last_played.map(|t| t.to_rfc3339());
        conn.execute(
            "INSERT INTO game_profiles (game_id, preferred_region, multipath_strategy, auto_optimize, last_played)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(game_id) DO UPDATE SET
               preferred_region = excluded.preferred_region,
               multipath_strategy = excluded.multipath_strategy,
               auto_optimize = excluded.auto_optimize,
               last_played = COALESCE(excluded.last_played, game_profiles.last_played)",
            params![
                game_id,
                preferred_region,
                strat_json,
                if auto_optimize { 1 } else { 0 },
                lp
            ],
        )?;
        Ok(())
    }

    pub fn load_game_profiles(
        &self,
    ) -> Result<Vec<(String, Option<String>, MultipathStrategy, bool, Option<DateTime<Utc>>)>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT game_id, preferred_region, multipath_strategy, auto_optimize, last_played FROM game_profiles",
        )?;
        let rows = stmt.query_map([], |row| {
            let gid: String = row.get(0)?;
            let pref: Option<String> = row.get(1)?;
            let strat_str: String = row.get(2)?;
            let auto_opt: i64 = row.get(3)?;
            let lp_str: Option<String> = row.get(4)?;
            let strategy: MultipathStrategy =
                serde_json::from_str(&strat_str).unwrap_or(MultipathStrategy::RedundantCritical);
            let lp = lp_str.and_then(|s| DateTime::parse_from_rfc3339(&s).ok().map(|d| d.with_timezone(&Utc)));
            Ok((gid, pref, strategy, auto_opt != 0, lp))
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn save_custom_game(&self, id: &str, name: &str, executables: &[String], ports: &[String]) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO custom_games (id, name, executables_json, ports_json)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               executables_json = excluded.executables_json,
               ports_json = excluded.ports_json",
            params![
                id,
                name,
                serde_json::to_string(executables)?,
                serde_json::to_string(ports)?,
            ],
        )?;
        Ok(())
    }

    pub fn load_custom_games(&self) -> Result<Vec<(String, String, Vec<String>, Vec<String>)>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, name, executables_json, ports_json FROM custom_games")?;
        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let name: String = row.get(1)?;
            let exes_s: String = row.get(2)?;
            let ports_s: String = row.get(3)?;
            let exes: Vec<String> = serde_json::from_str(&exes_s).unwrap_or_default();
            let ports: Vec<String> = serde_json::from_str(&ports_s).unwrap_or_default();
            Ok((id, name, exes, ports))
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn insert_session(&self, rec: &SessionRecord) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let mode_str = serde_json::to_string(&rec.mode)?;
        conn.execute(
            "INSERT INTO sessions (id, started_at, ended_at, game_name, mode, node_name, baseline_rtt_ms, optimized_rtt_ms, avg_jitter_ms, packet_loss_pct, route_switches)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
               ended_at = excluded.ended_at,
               mode = excluded.mode,
               node_name = excluded.node_name,
               baseline_rtt_ms = excluded.baseline_rtt_ms,
               optimized_rtt_ms = excluded.optimized_rtt_ms,
               avg_jitter_ms = excluded.avg_jitter_ms,
               packet_loss_pct = excluded.packet_loss_pct,
               route_switches = excluded.route_switches",
            params![
                rec.id,
                rec.started_at.to_rfc3339(),
                rec.ended_at.map(|t| t.to_rfc3339()),
                rec.game_name,
                mode_str,
                rec.node_name,
                rec.baseline_rtt_ms,
                rec.optimized_rtt_ms,
                rec.avg_jitter_ms,
                rec.packet_loss_pct,
                rec.route_switches as i64,
            ],
        )?;
        Ok(())
    }

    pub fn list_sessions(&self, limit: usize) -> Result<Vec<SessionRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, started_at, ended_at, game_name, mode, node_name, baseline_rtt_ms, optimized_rtt_ms, avg_jitter_ms, packet_loss_pct, route_switches
             FROM sessions ORDER BY started_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            let started_s: String = row.get(1)?;
            let ended_s: Option<String> = row.get(2)?;
            let mode_s: String = row.get(4)?;
            let started_at = DateTime::parse_from_rfc3339(&started_s)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            let ended_at = ended_s
                .and_then(|s| DateTime::parse_from_rfc3339(&s).ok().map(|d| d.with_timezone(&Utc)));
            let mode: OptimizationMode =
                serde_json::from_str(&mode_s).unwrap_or(OptimizationMode::LocalDiagnostics);
            Ok(SessionRecord {
                id: row.get(0)?,
                started_at,
                ended_at,
                game_name: row.get(3)?,
                mode,
                node_name: row.get(5)?,
                baseline_rtt_ms: row.get(6)?,
                optimized_rtt_ms: row.get(7)?,
                avg_jitter_ms: row.get(8)?,
                packet_loss_pct: row.get(9)?,
                route_switches: row.get::<_, i64>(10)? as u64,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_and_sessions_roundtrip() {
        let st = Storage::open_in_memory().unwrap();
        let mut settings = EngineSettings::default();
        settings.mtu = 1380;
        settings.preferred_region = "us-west".into();
        st.save_settings(&settings).unwrap();
        let loaded = st.load_settings().unwrap();
        assert_eq!(loaded.mtu, 1380);
        assert_eq!(loaded.preferred_region, "us-west");

        let rec = SessionRecord {
            id: "sess-1".into(),
            started_at: Utc::now(),
            ended_at: Some(Utc::now()),
            game_name: "Valorant".into(),
            mode: OptimizationMode::TunneledOptimization,
            node_name: Some("US-West-01".into()),
            baseline_rtt_ms: 48.0,
            optimized_rtt_ms: 31.0,
            avg_jitter_ms: 1.4,
            packet_loss_pct: 0.0,
            route_switches: 1,
        };
        st.insert_session(&rec).unwrap();
        let list = st.list_sessions(10).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].game_name, "Valorant");
    }
}
