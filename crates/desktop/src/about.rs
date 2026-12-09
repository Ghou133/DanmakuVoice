//! Official destinations shared with the desktop release checker.
pub const REPOSITORY: &str = "https://github.com/Ghou133/DanmakuVoice";
pub const RELEASES: &str = "https://github.com/Ghou133/DanmakuVoice/releases/latest";
pub const STORE_UPDATES: &str = "ms-windows-store://downloadsandupdates";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateChannel {
    Store,
    GitHub,
}

impl UpdateChannel {
    pub fn installed() -> Result<Self, String> {
        Ok(if crate::installed_package_root()?.is_some() {
            Self::Store
        } else {
            Self::GitHub
        })
    }

    pub fn updates_page(self) -> &'static str {
        match self {
            Self::Store => STORE_UPDATES,
            Self::GitHub => RELEASES,
        }
    }

    /// The offline About page has no checked release asset. Only exact, fixed
    /// destinations for this installation can reach the system handler.
    pub fn resolve(self, requested: &str) -> Option<OfficialPage> {
        [REPOSITORY, self.updates_page()]
            .into_iter()
            .find(|&url| url == requested)
            .map(OfficialPage)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OfficialPage(&'static str);

impl OfficialPage {
    pub fn url(self) -> &'static str {
        self.0
    }

    pub fn open(self) -> Result<(), String> {
        crate::system_page::open_official_page(self.url())
    }
}
