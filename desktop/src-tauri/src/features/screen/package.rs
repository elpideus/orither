//! The name Android knows an app by, as the phone says it. It becomes the name of a file, a line of a
//! menu entry, an argument and the id of a window, so it is checked before it is any of them.

use std::{fmt, ops::Deref};

use anyhow::{Error, Result, ensure};
use serde::Deserialize;

/// The most Android takes.
const LONGEST: usize = 223;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "String")]
pub struct Package(String);

impl Package {
    pub fn of(name: &str) -> Result<Self> {
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.');
        ensure!((1..=LONGEST).contains(&name.len()) && !name.starts_with('.') && name.bytes().all(plain), "no app has the name {name:?}");
        Ok(Self(name.to_owned()))
    }
}

impl TryFrom<String> for Package {
    type Error = Error;

    fn try_from(name: String) -> Result<Self> {
        Self::of(&name)
    }
}

impl Deref for Package {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Package {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_letters_digits_underscores_and_dots() {
        for name in ["com.whatsapp", "com.google.android.apps.maps", "org.example.App_2", "android"] {
            assert_eq!(Package::of(name).unwrap().to_string(), name);
        }
        let long = "a".repeat(LONGEST + 1);
        let odd = [
            "", ".", "..", ".hidden", "../../autostart/x", "a/b", r"a\b", r"\\host\share", "C:x", "a b", "a\nExec=x", "a\rExec=x", "a\0", "a\"", "a;b", "a%f", "a-b",
            "caf\u{e9}", &long,
        ];
        for name in odd {
            assert!(Package::of(name).is_err(), "{name:?}");
        }
        assert!(serde_json::from_value::<Package>("com.whatsapp".into()).is_ok());
        assert!(serde_json::from_value::<Package>("../x".into()).is_err());
    }
}
