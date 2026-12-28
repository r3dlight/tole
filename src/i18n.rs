//! Interface texts, in French and in English.
//!
//! Each text is written in both where it is used, see [`Lang::pick`].

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Fr,
    En,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::Fr, Lang::En];

    /// Code saved with the plugin state and shown on the language button.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Fr => "fr",
            Lang::En => "en",
        }
    }

    /// One of two texts, by the language.
    pub fn pick(self, fr: &'static str, en: &'static str) -> &'static str {
        match self {
            Lang::Fr => fr,
            Lang::En => en,
        }
    }

    /// The next language, for the button that cycles through them.
    pub fn next(self) -> Lang {
        let index = Self::ALL.iter().position(|&lang| lang == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    /// Recognises a code or a locale (`fr`, `fr_FR.UTF-8`, `en-GB`…).
    pub fn from_locale(locale: &str) -> Option<Lang> {
        let prefix = locale.get(..2)?.to_ascii_lowercase();
        Self::ALL.into_iter().find(|lang| lang.code() == prefix)
    }

    /// System language from `LC_ALL`, `LC_MESSAGES` then `LANG`; English by default.
    pub fn system() -> Lang {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.is_empty())
            .and_then(|value| Self::from_locale(&value))
            .unwrap_or(Lang::En)
    }

    /// The saved setting is empty until the user chooses: the system is followed.
    pub fn from_setting(setting: &str) -> Lang {
        Self::from_locale(setting).unwrap_or_else(Self::system)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locale_gives_its_language() {
        assert_eq!(Lang::from_locale("fr_FR.UTF-8"), Some(Lang::Fr));
        assert_eq!(Lang::from_locale("en-GB"), Some(Lang::En));
        assert_eq!(Lang::from_locale("de_DE"), None);
        assert_eq!(Lang::Fr.next(), Lang::En);
        assert_eq!(Lang::Fr.pick("oui", "yes"), "oui");
    }
}
