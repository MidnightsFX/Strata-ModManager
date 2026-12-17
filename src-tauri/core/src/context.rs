use crate::common::bepinex::commands::SourcesEvent;
use crate::common::deploy::Waiting;
use crate::common::game::Games;
use crate::common::mods::Progress;
use crate::common::trouble::Exited;
use crate::settings::Shared;
use crate::steam::client::WorkerEvent;
use crate::steam::commands::SteamState;
use crate::steam::steamcmd::LineEvent;
use serde::Serialize;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub trait Host: Send + Sync {
    fn emit(&self, event: Event);
    /// Lets the window show local files under `dir`, such as mod icons.
    fn allow_files(&self, _dir: &Path, _recursive: bool) {}
}

/// What the games report while they work. The window gets each as the event `name()`, with
/// the inner value as its payload.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Event {
    ModsProgress(Progress),
    SteamProgress(WorkerEvent),
    SteamCmdLine(LineEvent),
    /// A mod's installer has questions, answered through `DeployOps::fomod_answer`.
    Fomod(Waiting),
    Sources(SourcesEvent),
    GameExited(Exited),
}

impl Event {
    pub fn name(&self) -> &'static str {
        match self {
            Event::ModsProgress(_) => "mods-progress",
            Event::SteamProgress(_) => "steam-progress",
            Event::SteamCmdLine(_) => "steamcmd-line",
            Event::Fomod(_) => "fomod",
            Event::Sources(_) => "bepinex-sources",
            Event::GameExited(_) => "game-exited",
        }
    }
}

type Boxed = Box<dyn Any + Send + Sync>;

/// The state each game keeps, by type, gathered while the `Core` is made.
#[derive(Default)]
pub struct States(HashMap<TypeId, Boxed>);

impl States {
    /// Keeps `value` unless one of its type is kept already. Returns whether it was kept.
    pub fn manage<T: Send + Sync + 'static>(&mut self, value: T) -> bool {
        if self.has::<T>() {
            return false;
        }
        self.0.insert(TypeId::of::<T>(), Box::new(value));
        true
    }

    pub fn has<T: Send + Sync + 'static>(&self) -> bool {
        self.0.contains_key(&TypeId::of::<T>())
    }
}

struct Inner {
    root_dir: PathBuf,
    games: Games,
    states: States,
    host: Box<dyn Host>,
}

/// Cheap to clone: every clone is the same app.
#[derive(Clone)]
pub struct Core(Arc<Inner>);

impl Core {
    /// `root_dir` is the app's data folder; each game keeps its files in `<root_dir>/<id>`.
    pub fn new(root_dir: PathBuf, games: Games, host: impl Host + 'static) -> Core {
        let mut states = States::default();
        states.manage(Shared::new(root_dir.clone()));
        states.manage(SteamState::default());
        for g in games.iter() {
            g.manage(&mut states, &root_dir);
        }
        Core(Arc::new(Inner { root_dir, games, states, host: Box::new(host) }))
    }

    pub fn root_dir(&self) -> &Path {
        &self.0.root_dir
    }

    pub fn games(&self) -> &Games {
        &self.0.games
    }

    /// The kept state of type `T`. Asking for a type nothing keeps is a bug, so it panics.
    pub fn state<T: Send + Sync + 'static>(&self) -> &T {
        self.try_state().unwrap_or_else(|| panic!("no state of type {} is kept", std::any::type_name::<T>()))
    }

    pub fn try_state<T: Send + Sync + 'static>(&self) -> Option<&T> {
        self.0.states.0.get(&TypeId::of::<T>()).and_then(|b| b.downcast_ref())
    }

    pub fn emit(&self, event: Event) {
        self.0.host.emit(event);
    }

    pub fn allow_files(&self, dir: &Path, recursive: bool) {
        self.0.host.allow_files(dir, recursive);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    pub struct Quiet(pub Arc<Mutex<Vec<&'static str>>>);

    impl Host for Quiet {
        fn emit(&self, event: Event) {
            self.0.lock().unwrap().push(event.name());
        }
    }

    #[test]
    fn states_are_kept_once_by_type() {
        let mut s = States::default();
        assert!(s.manage(1u32));
        assert!(!s.manage(2u32), "the first one stays");
        assert!(s.has::<u32>() && !s.has::<u64>());
    }

    #[test]
    fn a_core_keeps_every_games_state_and_tells_its_host() {
        let root = std::env::temp_dir().join(format!("strata-core-{}", std::process::id()));
        let heard = Quiet::default();
        let log = heard.0.clone();
        let core = Core::new(root.clone(), crate::games::all(), heard);
        assert_eq!(core.root_dir(), root);
        assert!(core.try_state::<Shared>().is_some() && core.try_state::<SteamState>().is_some());
        for g in core.games().iter() {
            assert_eq!(g.data_dir(&core), root.join(g.def().id), "{}", g.def().id);
        }
        assert!(core.try_state::<String>().is_none());
        core.emit(Event::SteamCmdLine(LineEvent { line: "x".into() }));
        assert_eq!(*log.lock().unwrap(), ["steamcmd-line"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn events_carry_only_their_payload() {
        let e = Event::SteamCmdLine(LineEvent { line: "Success".into() });
        assert_eq!(serde_json::to_string(&e).unwrap(), r#"{"line":"Success"}"#);
    }
}
