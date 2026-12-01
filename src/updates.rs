use anyhow::{Context, Result};
use eframe::egui;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};
pub(crate) const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASES_API: &str =
    "https://api.github.com/repos/Virlez/swtor-rp-companion/releases?per_page=100";
const RELEASES_PAGE: &str = "https://github.com/Virlez/swtor-rp-companion/releases";
const RESPONSE_LIMIT: u64 = 4 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub check_on_startup: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            check_on_startup: true,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Update {
    pub version: String,
    pub release_url: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
}

fn select_update(releases: &[Release], current: &Version) -> Option<Update> {
    releases
        .iter()
        .filter(|release| !release.draft)
        .filter_map(|release| {
            let version = Version::parse(
                release
                    .tag_name
                    .strip_prefix('v')
                    .unwrap_or(&release.tag_name),
            )
            .ok()?;
            // Alpha/beta builds follow previews; stable builds only follow stable releases.
            if (current.pre.is_empty() && (release.prerelease || !version.pre.is_empty()))
                || !version.cmp_precedence(current).is_gt()
            {
                return None;
            }
            let prefix = format!("Nexus-RP-{version}-windows-x64");
            if !release.assets.iter().any(|asset| {
                asset.state == "uploaded"
                    && asset.size > 0
                    && (asset.name == format!("{prefix}-setup.exe")
                        || asset.name == format!("{prefix}.zip"))
            }) {
                return None;
            }
            Some((version, release))
        })
        .max_by(|(left, _), (right, _)| left.cmp_precedence(right))
        .map(|(version, release)| {
            // Build our own project URL rather than opening a URL supplied by the response.
            let mut url = reqwest::Url::parse(RELEASES_PAGE).expect("fixed releases URL");
            url.path_segments_mut()
                .expect("https URL")
                .push("tag")
                .push(&release.tag_name);
            Update {
                version: version.to_string(),
                release_url: url.to_string(),
            }
        })
}

fn fetch_update() -> Result<Option<Update>> {
    let response = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("NexusRP/", env!("CARGO_PKG_VERSION")))
        .build()?
        .get(RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .context("Connexion à GitHub impossible. Réessaie lorsque la connexion sera rétablie.")?;
    match response.status().as_u16() {
        200 => {}
        403 | 429 => anyhow::bail!("GitHub limite les vérifications. Réessaie plus tard."),
        404 => anyhow::bail!("Les releases publiques de Nexus sont indisponibles pour le moment."),
        status => {
            anyhow::bail!("Vérification indisponible (GitHub : {status}). Réessaie plus tard.")
        }
    }
    let mut bytes = Vec::new();
    response.take(RESPONSE_LIMIT + 1).read_to_end(&mut bytes)?;
    anyhow::ensure!(
        bytes.len() as u64 <= RESPONSE_LIMIT,
        "Réponse GitHub trop volumineuse."
    );
    let releases: Vec<Release> =
        serde_json::from_slice(&bytes).context("Réponse GitHub invalide.")?;
    Ok(select_update(&releases, &Version::parse(CURRENT_VERSION)?))
}

#[derive(Default)]
pub(crate) enum CheckState {
    #[default]
    Idle,
    Checking,
    Current,
    Available(Update),
    Failed(String),
}

#[derive(Default)]
pub(crate) struct Checker {
    pub state: CheckState,
    pub dismissed: bool,
    receiver: Option<Receiver<std::result::Result<Option<Update>, String>>>,
}

impl Checker {
    pub fn start(&mut self, ctx: &egui::Context) {
        if self.receiver.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        match std::thread::Builder::new()
            .name("nexus-updates".into())
            .spawn(move || {
                let _ = sender.send(fetch_update().map_err(|error| error.to_string()));
                ctx.request_repaint();
            }) {
            Ok(_) => {
                self.receiver = Some(receiver);
                self.state = CheckState::Checking;
                self.dismissed = false;
            }
            Err(_) => {
                self.state = CheckState::Failed("Impossible de démarrer la vérification.".into())
            }
        }
    }

    pub fn poll(&mut self) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Err("La vérification a été interrompue. Réessaie.".into())
            }
        };
        self.receiver = None;
        self.state = match result {
            Ok(Some(update)) => CheckState::Available(update),
            Ok(None) => CheckState::Current,
            Err(error) => CheckState::Failed(error),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> Release {
        let version = tag.trim_start_matches('v');
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: version.contains('-'),
            assets: vec![Asset {
                name: format!("Nexus-RP-{version}-windows-x64-setup.exe"),
                state: "uploaded".into(),
                size: 1024,
            }],
        }
    }

    #[test]
    fn compares_alpha_numbers_numerically_and_selects_highest_version() {
        let current = Version::parse("0.1.0-alpha.2").unwrap();
        let update = select_update(
            &[release("v0.1.0-alpha.10"), release("0.1.0-alpha.3")],
            &current,
        )
        .unwrap();
        assert_eq!(update.version, "0.1.0-alpha.10");
        assert_eq!(
            update.release_url,
            format!("{RELEASES_PAGE}/tag/v0.1.0-alpha.10")
        );
    }

    #[test]
    fn never_offers_same_version_downgrade_or_build_metadata_as_an_update() {
        let current = Version::parse("0.1.0-alpha.2").unwrap();
        assert!(select_update(
            &[
                release("0.1.0-alpha.1"),
                release("0.1.0-alpha.2"),
                release("0.1.0-alpha.2+build.9")
            ],
            &current
        )
        .is_none());
    }

    #[test]
    fn stable_builds_ignore_previews_and_alpha_builds_can_move_to_stable() {
        assert!(select_update(
            &[release("0.2.0-beta.1")],
            &Version::parse("0.1.0").unwrap()
        )
        .is_none());
        assert!(select_update(
            &[release("0.1.0")],
            &Version::parse("0.1.0-alpha.1").unwrap()
        )
        .is_some());
        let mut preview = release("0.2.0");
        preview.prerelease = true;
        assert!(select_update(&[preview], &Version::parse("0.1.0").unwrap()).is_none());
    }

    #[test]
    fn ignores_drafts_invalid_tags_and_releases_without_a_ready_windows_package() {
        let mut draft = release("0.2.0");
        draft.draft = true;
        let mut empty = release("0.3.0");
        empty.assets.clear();
        let mut wrong = release("0.4.0");
        wrong.assets[0].name = "source.zip".into();
        let mut pending = release("0.5.0");
        pending.assets[0].state = "open".into();
        let mut zero = release("0.6.0");
        zero.assets[0].size = 0;
        assert!(select_update(
            &[draft, empty, wrong, pending, zero, release("nightly")],
            &Version::parse("0.1.0").unwrap()
        )
        .is_none());
    }

    #[test]
    fn portable_packages_and_an_empty_release_list_are_supported() {
        let current = Version::parse("0.1.0-alpha.1").unwrap();
        let mut portable = release("0.1.0-alpha.2");
        portable.assets[0].name = "Nexus-RP-0.1.0-alpha.2-windows-x64.zip".into();
        assert!(select_update(&[portable], &current).is_some());
        assert!(select_update(&[], &current).is_none());
    }

    #[test]
    fn old_preferences_enable_the_startup_check_and_respect_opt_out() {
        assert!(
            serde_json::from_str::<Preferences>("{}")
                .unwrap()
                .check_on_startup
        );
        let preferences: Preferences =
            serde_json::from_str(r#"{"check_on_startup":false}"#).unwrap();
        assert!(!preferences.check_on_startup);
    }

    #[test]
    fn background_errors_and_disconnects_leave_the_checker_available_for_retry() {
        for send_error in [true, false] {
            let (sender, receiver) = mpsc::channel();
            let mut checker = Checker {
                state: CheckState::Checking,
                receiver: Some(receiver),
                ..Default::default()
            };
            if send_error {
                sender.send(Err("Hors ligne".into())).unwrap();
            }
            drop(sender);
            checker.poll();
            assert!(matches!(checker.state, CheckState::Failed(_)));
            assert!(checker.receiver.is_none());
        }
    }
}
