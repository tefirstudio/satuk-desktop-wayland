use std::collections::BTreeMap;

use satuk::bindings::{Action, Chord};
use satuk::config::Config;
use satuk::desktop::Desktop;
use satuk::diagnostic::Diagnostic;
use satuk::effect::Effect;
use satuk::event::Event;
use satuk::output::Output;

pub struct Policy {
    desktop: Desktop,
    bindings: BTreeMap<Chord, Action>,
}

impl Policy {
    pub fn new(output: Output) -> (Policy, Vec<Effect>) {
        let (desktop, effects) = Desktop::new(Config::default(), vec![output]);
        let mut bindings = desktop.config().bindings.iter().collect::<BTreeMap<_, _>>();
        for (chord, action) in Self::binding_map(&effects) {
            bindings.insert(chord, action);
        }
        (Policy { desktop, bindings }, effects)
    }

    fn binding_map(effects: &[Effect]) -> BTreeMap<Chord, Action> {
        let mut map = BTreeMap::new();
        for effect in effects {
            if let Effect::Bindings(list) = effect {
                map = list.iter().copied().collect();
            }
        }
        map
    }

    pub fn apply(&mut self, event: Event) -> Vec<Effect> {
        let effects = self.desktop.apply(event);
        self.observe(&effects);
        effects
    }

    pub fn observe(&mut self, effects: &[Effect]) {
        for effect in effects {
            if let Effect::Bindings(list) = effect {
                self.bindings = list.iter().copied().collect();
            }
        }
    }

    pub fn desktop_mut(&mut self) -> &mut Desktop {
        &mut self.desktop
    }

    pub fn is_bound(&self, chord: &Chord) -> bool {
        self.bindings.contains_key(chord)
    }

    pub fn desktop(&self) -> &Desktop {
        &self.desktop
    }

    pub fn desktop_file(&self, app: satuk::effect::App) -> Option<String> {
        let apps = &self.desktop.config().apps;
        match app {
            satuk::effect::App::Terminal => apps.terminal.clone(),
            satuk::effect::App::Files => apps.files.clone(),
            satuk::effect::App::Browser => apps.browser.clone(),
        }
    }
}

pub fn fallback_diagnostic() -> Diagnostic {
    Diagnostic::error("config.unavailable", "config parse unavailable", None, None)
}
