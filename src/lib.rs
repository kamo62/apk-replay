mod apk;
mod binary;
mod dex;
mod manifest;
mod vm;

#[cfg(target_arch = "wasm32")]
mod wasm;

use std::fmt::{self, Display, Formatter};

use dex::Dex;
use serde_json::{json, Value};
use vm::Machine;

const PROFILE: &str = "classic-view-probe-v0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Malformed,
    Unsupported,
    State,
    Execution,
}

impl ErrorKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::Unsupported => "unsupported",
            Self::State => "state",
            Self::Execution => "execution",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
}

impl Error {
    fn malformed(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Malformed,
            message: message.into(),
        }
    }

    fn unsupported(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Unsupported,
            message: message.into(),
        }
    }

    fn state(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::State,
            message: message.into(),
        }
    }

    fn execution(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Execution,
            message: message.into(),
        }
    }

    fn context(self, location: &str) -> Self {
        Self {
            kind: self.kind,
            message: format!("{location}: {}", self.message),
        }
    }

    pub fn as_json(&self) -> Value {
        json!({"ok": false, "kind": self.kind.as_str(), "message": self.message})
    }
}

impl Display for Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.as_str(), self.message)
    }
}

impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

pub struct Runtime {
    manifest: manifest::Manifest,
    dex: Dex,
    class: u32,
    machine: Option<Machine>,
    checkpoint: Option<Machine>,
    probe: Option<i32>,
}

impl Runtime {
    pub fn load(apk: &[u8]) -> Result<Self> {
        let (manifest, dex) = apk::unpack(apk)?;
        let manifest = manifest::parse(&manifest)?;
        let dex = Dex::parse(dex)?;
        let descriptor = format!("L{};", manifest.launcher.replace('.', "/"));
        let class = dex.defined_class(&descriptor).ok_or_else(|| {
            Error::unsupported(format!("launcher {descriptor} is absent from classes.dex"))
        })?;
        Ok(Self {
            manifest,
            dex,
            class,
            machine: None,
            checkpoint: None,
            probe: None,
        })
    }

    pub fn probe(&mut self) -> Result<i32> {
        let result = Machine::probe(&self.dex, self.class)?;
        self.probe = Some(result);
        Ok(result)
    }

    pub fn launch(&mut self) -> Result<()> {
        self.machine = Some(Machine::launch(
            &self.dex,
            self.class,
            self.machine.as_ref(),
        )?);
        Ok(())
    }

    pub fn tap(&mut self) -> Result<()> {
        self.update(Machine::tap)
    }

    pub fn advance(&mut self, elapsed_ms: u32) -> Result<()> {
        self.update(|machine, dex| machine.advance(dex, elapsed_ms))
    }

    pub fn save(&mut self) -> Result<()> {
        let active = self
            .machine
            .as_ref()
            .ok_or_else(|| Error::state("launch the APK before saving a checkpoint"))?;
        self.checkpoint = Some(active.clone());
        Ok(())
    }

    pub fn restore(&mut self) -> Result<()> {
        let checkpoint = self
            .checkpoint
            .as_ref()
            .ok_or_else(|| Error::state("save a checkpoint before restoring"))?;
        self.machine = Some(checkpoint.clone());
        Ok(())
    }

    fn update(&mut self, action: impl FnOnce(&mut Machine, &Dex) -> Result<()>) -> Result<()> {
        let mut next = self
            .machine
            .as_ref()
            .ok_or_else(|| Error::state("launch the APK first"))?
            .clone();
        action(&mut next, &self.dex)?;
        self.machine = Some(next);
        Ok(())
    }

    pub fn snapshot(&self) -> Value {
        let views = self
            .machine
            .as_ref()
            .map(|machine| machine.views(&self.dex))
            .unwrap_or_default();
        json!({
            "ok": true,
            "profile": PROFILE,
            "package": self.manifest.package,
            "activity": self.manifest.launcher,
            "dexVersion": self.dex.version,
            "probe": self.probe,
            "views": views,
            "nowMs": self.machine.as_ref().map_or(0, Machine::now_ms),
            "pendingCallbacks": self.machine.as_ref().map_or(0, Machine::pending),
            "checkpointSaved": self.checkpoint.is_some(),
        })
    }
}

pub const MAX_APK_BYTES: usize = apk::MAX_APK;
