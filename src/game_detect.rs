use crate::audio::AudioSession;
use crate::config::GameConfig;
use std::collections::HashSet;

#[derive(Clone, Copy)]
struct Candidate<'a> {
    process_id: u32,
    executable: &'a str,
    is_spotify: bool,
    is_foreground: bool,
    is_fullscreen: bool,
}

pub struct GameSelector {
    include: HashSet<String>,
    exclude: HashSet<String>,
    locked_pid: Option<u32>,
}

impl GameSelector {
    pub fn new(config: &GameConfig) -> Self {
        let mut selector = Self {
            include: HashSet::new(),
            exclude: HashSet::new(),
            locked_pid: None,
        };
        selector.update_config(config);
        selector
    }

    pub fn update_config(&mut self, config: &GameConfig) {
        self.include = normalize(&config.include);
        self.exclude = normalize(&config.exclude);
        self.locked_pid = None;
    }

    pub fn select(&mut self, sessions: &[AudioSession]) -> Option<u32> {
        let candidates = sessions.iter().map(|session| Candidate {
            process_id: session.process_id,
            executable: session.executable.as_ref(),
            is_spotify: session.is_spotify,
            is_foreground: session.is_foreground,
            is_fullscreen: session.is_fullscreen,
        });

        self.pick(candidates)
    }

    fn pick<'a>(&mut self, candidates: impl Iterator<Item = Candidate<'a>> + Clone) -> Option<u32> {
        if let Some(included) = self.best_included(candidates.clone()) {
            self.locked_pid = Some(included.process_id);
            return Some(included.process_id);
        }
        if let Some(pid) = self.locked_pid {
            // A fullscreen app takes the lock from a windowed one (launcher, overlay).
            let fullscreen_elsewhere = self
                .choose(candidates.clone())
                .is_some_and(|best| best.is_fullscreen && best.process_id != pid);
            if !fullscreen_elsewhere && candidates.clone().any(|c| c.process_id == pid) {
                return Some(pid);
            }
        }
        let selected = self.choose(candidates)?;
        self.locked_pid = Some(selected.process_id);
        Some(selected.process_id)
    }

    fn best_included<'a>(
        &self,
        candidates: impl Iterator<Item = Candidate<'a>>,
    ) -> Option<Candidate<'a>> {
        candidates
            .filter(|candidate| !candidate.is_spotify && self.is_included(candidate.executable))
            .max_by_key(|candidate| candidate.is_foreground)
    }

    fn choose<'a>(&self, candidates: impl Iterator<Item = Candidate<'a>>) -> Option<Candidate<'a>> {
        candidates
            .filter(|candidate| !candidate.is_spotify && !self.is_excluded(candidate.executable))
            .max_by_key(|candidate| {
                if candidate.is_fullscreen {
                    3
                } else if candidate.is_foreground {
                    2
                } else {
                    1
                }
            })
    }

    fn is_included(&self, executable: &str) -> bool {
        self.include
            .iter()
            .any(|name| executable.eq_ignore_ascii_case(name))
    }

    fn is_excluded(&self, executable: &str) -> bool {
        self.exclude
            .iter()
            .any(|name| executable.eq_ignore_ascii_case(name))
    }
}

fn normalize(names: &[String]) -> HashSet<String> {
    names
        .iter()
        .map(|name| name.trim().to_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(pid: u32, executable: &str, foreground: bool, fullscreen: bool) -> Candidate<'_> {
        Candidate {
            process_id: pid,
            executable,
            is_spotify: false,
            is_foreground: foreground,
            is_fullscreen: fullscreen,
        }
    }

    #[test]
    fn include_override_beats_fullscreen_candidate() {
        let config = GameConfig {
            include: vec!["wanted.exe".into()],
            exclude: Vec::new(),
        };
        let selector = GameSelector::new(&config);
        let candidates = [
            candidate(1, "fullscreen.exe", true, true),
            candidate(2, "wanted.exe", false, false),
        ];
        assert_eq!(
            selector
                .best_included(candidates.into_iter())
                .unwrap()
                .process_id,
            2
        );
    }

    #[test]
    fn fullscreen_candidate_beats_foreground_candidate() {
        let selector = GameSelector::new(&GameConfig::default());
        let candidates = [
            candidate(1, "foreground.exe", true, false),
            candidate(2, "fullscreen.exe", true, true),
        ];
        assert_eq!(
            selector.choose(candidates.into_iter()).unwrap().process_id,
            2
        );
    }

    #[test]
    fn fullscreen_game_takes_lock_from_windowed_app() {
        let mut selector = GameSelector::new(&GameConfig::default());
        let launcher = candidate(1, "launcher.exe", true, false);
        assert_eq!(selector.pick([launcher].into_iter()), Some(1));
        let game = candidate(2, "game.exe", true, true);
        assert_eq!(selector.pick([launcher, game].into_iter()), Some(2));
        let alt_tabbed = candidate(2, "game.exe", false, false);
        assert_eq!(selector.pick([launcher, alt_tabbed].into_iter()), Some(2));
    }

    #[test]
    fn include_override_can_include_an_excluded_name() {
        let config = GameConfig {
            include: vec!["chrome.exe".into()],
            exclude: vec!["chrome.exe".into()],
        };
        let selector = GameSelector::new(&config);
        let candidates = [candidate(3, "chrome.exe", false, false)];
        assert_eq!(
            selector
                .best_included(candidates.into_iter())
                .unwrap()
                .process_id,
            3
        );
    }
}
