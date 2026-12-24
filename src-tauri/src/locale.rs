use serde::Serialize;

// Keep both versions of launcher messages so a running session can switch language.
// Commands, process output and external diagnostics have only their original text.
#[derive(Clone, Debug, Serialize)]
pub struct Message {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub en: Option<String>,
}

impl Message {
    pub fn translated(zh: String, en: String) -> Self {
        Self {
            text: zh,
            en: Some(en),
        }
    }

    pub fn get(&self, english: bool) -> &str {
        if english {
            self.en.as_deref().unwrap_or(&self.text)
        } else {
            &self.text
        }
    }
}

impl From<String> for Message {
    fn from(text: String) -> Self {
        Self { text, en: None }
    }
}

impl From<&str> for Message {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

macro_rules! tr {
    ($zh:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        $crate::locale::Message::translated(format!($zh $(, $arg)*), format!($en $(, $arg)*))
    };
}
