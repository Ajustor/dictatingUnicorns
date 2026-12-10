//! What the main window says about an update.

use domain::update::Version;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateNews {
    /// Updates are only told: to install from the site.
    Available(Version),
    /// The executable was replaced.
    NextLaunch(Version),
    /// The installer runs when the app is closed.
    OnQuit(Version),
}

impl UpdateNews {
    pub fn text(&self) -> String {
        match self {
            Self::Available(v) => {
                format!("La version {v} est sortie : téléchargez-la sur le site.")
            }
            Self::NextLaunch(v) => {
                format!("Version {v} installée : elle sera là au prochain lancement.")
            }
            Self::OnQuit(v) => {
                format!("Version {v} prête : elle s'installera quand vous fermerez l'app.")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    const V: Version = Version {
        major: 0,
        minor: 2,
        patch: 0,
    };

    #[rstest]
    #[case(
        UpdateNews::Available(V),
        "La version 0.2.0 est sortie : téléchargez-la sur le site."
    )]
    #[case(
        UpdateNews::NextLaunch(V),
        "Version 0.2.0 installée : elle sera là au prochain lancement."
    )]
    #[case(
        UpdateNews::OnQuit(V),
        "Version 0.2.0 prête : elle s'installera quand vous fermerez l'app."
    )]
    fn each_news_says_what_to_expect(#[case] news: UpdateNews, #[case] expected: &str) {
        assert_eq!(news.text(), expected);
    }
}
