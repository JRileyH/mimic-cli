//! What every test needs: a mock mimic server, a ~/.config/mimic of its own, a folder to work in, and the
//! `mimic` binary pointed at all three. The mock answers with the docs' own examples
//! (tests/fixtures/responses), which `contract.rs` checks against the server's OpenAPI spec.

#![allow(dead_code)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;
use tempfile::TempDir;

pub const KEY: &str = "mimic_test_key_0123456789";

pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// A response from the docs, as text.
pub fn fixture(name: &str) -> String {
    std::fs::read_to_string(fixtures().join("responses").join(format!("{name}.json"))).unwrap()
}

pub fn fixture_json(name: &str) -> Value {
    serde_json::from_str(&fixture(name)).unwrap()
}

pub struct World {
    pub server: mockito::ServerGuard,
    pub home: TempDir,
    pub work: TempDir,
}

impl World {
    pub fn new() -> Self {
        World {
            server: mockito::Server::new(),
            home: TempDir::new().unwrap(),
            work: TempDir::new().unwrap(),
        }
    }

    /// `mimic`, pointed at the mock server with a key, in the work folder.
    pub fn mimic(&self) -> Command {
        let mut command = Command::cargo_bin("mimic").unwrap();
        command
            .current_dir(self.work.path())
            .env("HOME", self.home.path())
            .env("MIMIC_HOME", self.mimic_home())
            .env_remove("XDG_CONFIG_HOME")
            .env("MIMIC_HOST", self.server.url())
            .env("MIMIC_API_KEY", KEY)
            .env("MIMIC_NO_OPEN", "1")
            .env("NO_COLOR", "1");
        command
    }

    /// `mimic` with no host or key in the environment: only what ~/.config/mimic/.env says.
    pub fn mimic_from_file(&self) -> Command {
        let mut command = self.mimic();
        command.env_remove("MIMIC_HOST").env_remove("MIMIC_API_KEY");
        command
    }

    pub fn mimic_home(&self) -> PathBuf {
        self.home.path().join(".config").join("mimic")
    }

    /// Write a file in the work folder.
    pub fn file(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.work.path().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.work.path().join(relative)
    }

    /// A mock answering JSON.
    pub fn json(&mut self, method: &str, path: &str, status: usize, body: &str) -> mockito::Mock {
        self.server
            .mock(method, path)
            .match_header("authorization", format!("Bearer {KEY}").as_str())
            .with_status(status)
            .with_header("content-type", "application/json")
            .with_body(body)
            .create()
    }

    /// `GET /api/records` answering the docs' library (monster-lizardfolk, spell-moonbeam), and
    /// a character, george.
    pub fn library(&mut self) -> mockito::Mock {
        let mut records = fixture_json("records");
        records["records"].as_array_mut().unwrap().push(serde_json::json!(
            {"id": "character-george", "type": "character", "slug": "george", "name": "George", "etag": "0cc175b9c0f1b6a831c399e269772661"}
        ));
        self.json("GET", "/api/records", 200, &records.to_string())
    }
}
