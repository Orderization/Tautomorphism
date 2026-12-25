use super::{gtk, keep_scroll_on_page};
use gtk::prelude::*;

// Display name, Google code, Baidu common-tier code. Empty codes omit a language.
// https://docs.cloud.google.com/translate/docs/languages
// https://baidufanyi.apifox.cn/doc-1006685
const LANGUAGES: &[(&str, &str, &str)] = &[
    ("Chinese (Simplified)", "zh-CN", "zh"),
    ("Chinese (Traditional)", "zh-TW", "cht"),
    ("English", "en", "en"),
    ("Japanese", "ja", "jp"),
    ("Korean", "ko", "kor"),
    ("French", "fr", "fra"),
    ("German", "de", "de"),
    ("Spanish", "es", "spa"),
    ("Abkhazian", "ab", ""),
    ("Acehnese", "ace", ""),
    ("Acholi", "ach", ""),
    ("Afrikaans", "af", ""),
    ("Akan", "ak", ""),
    ("Albanian", "sq", ""),
    ("Alur", "alz", ""),
    ("Amharic", "am", ""),
    ("Arabic", "ar", "ara"),
    ("Armenian", "hy", ""),
    ("Assamese", "as", ""),
    ("Awadhi", "awa", ""),
    ("Aymara", "ay", ""),
    ("Azerbaijani", "az", ""),
    ("Balinese", "ban", ""),
    ("Bambara", "bm", ""),
    ("Bashkir", "ba", ""),
    ("Basque", "eu", ""),
    ("Batak Karo", "btx", ""),
    ("Batak Simalungun", "bts", ""),
    ("Batak Toba", "bbc", ""),
    ("Belarusian", "be", ""),
    ("Bemba", "bem", ""),
    ("Bengali", "bn", ""),
    ("Betawi", "bew", ""),
    ("Bhojpuri", "bho", ""),
    ("Bikol", "bik", ""),
    ("Bosnian", "bs", ""),
    ("Breton", "br", ""),
    ("Bulgarian", "bg", "bul"),
    ("Burmese", "my", ""),
    ("Buryat", "bua", ""),
    ("Cantonese", "yue", "yue"),
    ("Catalan", "ca", ""),
    ("Cebuano", "ceb", ""),
    ("Chichewa", "ny", ""),
    ("Chiga", "cgg", ""),
    ("Chuvash", "cv", ""),
    ("Classical Chinese", "", "wyw"),
    ("Corsican", "co", ""),
    ("Crimean Tatar", "crh", ""),
    ("Croatian", "hr", ""),
    ("Czech", "cs", "cs"),
    ("Danish", "da", "dan"),
    ("Dinka", "din", ""),
    ("Divehi", "dv", ""),
    ("Dogri", "doi", ""),
    ("Dombe", "dov", ""),
    ("Dutch", "nl", "nl"),
    ("Dzongkha", "dz", ""),
    ("Esperanto", "eo", ""),
    ("Estonian", "et", "est"),
    ("Ewe", "ee", ""),
    ("Fijian", "fj", ""),
    ("Filipino (Tagalog)", "fil", ""),
    ("Finnish", "fi", "fin"),
    ("French (Canada)", "fr-CA", ""),
    ("French (France)", "fr-FR", ""),
    ("Fulah", "ff", ""),
    ("Ga", "gaa", ""),
    ("Galician", "gl", ""),
    ("Ganda", "lg", ""),
    ("Georgian", "ka", ""),
    ("Goan Konkani", "gom", ""),
    ("Greek", "el", "el"),
    ("Guarani", "gn", ""),
    ("Gujarati", "gu", ""),
    ("Haitian Creole", "ht", ""),
    ("Hakha Chin", "cnh", ""),
    ("Hausa", "ha", ""),
    ("Hawaiian", "haw", ""),
    ("Hebrew", "he", ""),
    ("Hiligaynon", "hil", ""),
    ("Hindi", "hi", ""),
    ("Hmong", "hmn", ""),
    ("Hungarian", "hu", "hu"),
    ("Hunsrik", "hrx", ""),
    ("Icelandic", "is", ""),
    ("Igbo", "ig", ""),
    ("Iloko", "ilo", ""),
    ("Indonesian", "id", ""),
    ("Irish", "ga", ""),
    ("Italian", "it", "it"),
    ("Javanese", "jv", ""),
    ("Kannada", "kn", ""),
    ("Kazakh", "kk", ""),
    ("Khmer", "km", ""),
    ("Kinyarwanda", "rw", ""),
    ("Kituba", "ktu", ""),
    ("Krio", "kri", ""),
    ("Kurdish (Kurmanji)", "ku", ""),
    ("Kurdish (Sorani)", "ckb", ""),
    ("Kyrgyz", "ky", ""),
    ("Lao", "lo", ""),
    ("Latgalian", "ltg", ""),
    ("Latin", "la", ""),
    ("Latvian", "lv", ""),
    ("Ligurian", "lij", ""),
    ("Limburgan", "li", ""),
    ("Lingala", "ln", ""),
    ("Lithuanian", "lt", ""),
    ("Lombard", "lmo", ""),
    ("Luo", "luo", ""),
    ("Luxembourgish", "lb", ""),
    ("Macedonian", "mk", ""),
    ("Maithili", "mai", ""),
    ("Makasar", "mak", ""),
    ("Malagasy", "mg", ""),
    ("Malay", "ms", ""),
    ("Malay (Jawi)", "ms-Arab", ""),
    ("Malayalam", "ml", ""),
    ("Maltese", "mt", ""),
    ("Maori", "mi", ""),
    ("Marathi", "mr", ""),
    ("Meadow Mari", "chm", ""),
    ("Meitei", "mni-Mtei", ""),
    ("Minangkabau", "min", ""),
    ("Mizo", "lus", ""),
    ("Mongolian", "mn", ""),
    ("Nepal Bhasa", "new", ""),
    ("Nepali", "ne", ""),
    ("Norwegian", "no", ""),
    ("Nuer", "nus", ""),
    ("Occitan", "oc", ""),
    ("Odia", "or", ""),
    ("Oromo", "om", ""),
    ("Pampanga", "pam", ""),
    ("Pangasinan", "pag", ""),
    ("Papiamento", "pap", ""),
    ("Pashto", "ps", ""),
    ("Pedi", "nso", ""),
    ("Persian", "fa", ""),
    ("Polish", "pl", "pl"),
    ("Portuguese", "pt", "pt"),
    ("Portuguese (Brazil)", "pt-BR", ""),
    ("Portuguese (Portugal)", "pt-PT", ""),
    ("Punjabi (Gurmukhi)", "pa", ""),
    ("Punjabi (Shahmukhi)", "pa-Arab", ""),
    ("Quechua", "qu", ""),
    ("Romanian", "ro", "rom"),
    ("Romany", "rom", ""),
    ("Rundi", "rn", ""),
    ("Russian", "ru", "ru"),
    ("Samoan", "sm", ""),
    ("Sango", "sg", ""),
    ("Sanskrit", "sa", ""),
    ("Scottish Gaelic", "gd", ""),
    ("Serbian", "sr", ""),
    ("Seselwa Creole French", "crs", ""),
    ("Shan", "shn", ""),
    ("Shona", "sn", ""),
    ("Sicilian", "scn", ""),
    ("Silesian", "szl", ""),
    ("Sindhi", "sd", ""),
    ("Sinhala", "si", ""),
    ("Slovak", "sk", ""),
    ("Slovenian", "sl", "slo"),
    ("Somali", "so", ""),
    ("South Ndebele", "nr", ""),
    ("Southern Sotho", "st", ""),
    ("Sundanese", "su", ""),
    ("Swahili", "sw", ""),
    ("Swati", "ss", ""),
    ("Swedish", "sv", "swe"),
    ("Tajik", "tg", ""),
    ("Tamil", "ta", ""),
    ("Tatar", "tt", ""),
    ("Telugu", "te", ""),
    ("Tetum", "tet", ""),
    ("Thai", "th", "th"),
    ("Tigrinya", "ti", ""),
    ("Tsonga", "ts", ""),
    ("Tswana", "tn", ""),
    ("Turkish", "tr", ""),
    ("Turkmen", "tk", ""),
    ("Ukrainian", "uk", ""),
    ("Urdu", "ur", ""),
    ("Uyghur", "ug", ""),
    ("Uzbek", "uz", ""),
    ("Vietnamese", "vi", "vie"),
    ("Welsh", "cy", ""),
    ("Western Frisian", "fy", ""),
    ("Xhosa", "xh", ""),
    ("Yiddish", "yi", ""),
    ("Yoruba", "yo", ""),
    ("Yucatec Maya", "yua", ""),
    ("Zulu", "zu", ""),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Provider {
    Google,
    Baidu,
    Local,
}

impl Provider {
    fn languages(self) -> impl Iterator<Item = (&'static str, &'static str)> {
        LANGUAGES
            .iter()
            .filter_map(move |&(name, google, baidu)| {
                let code = match self {
                    Self::Google => google,
                    Self::Baidu => baidu,
                    Self::Local => return None,
                };
                (!code.is_empty()).then_some((name, code))
            })
            .chain(
                crate::local::LANGUAGES
                    .iter()
                    .copied()
                    .filter(move |_| self == Self::Local),
            )
    }

    fn canonical(self, code: &str) -> &str {
        match (self, code) {
            (Self::Google | Self::Local, "zh") => "zh-CN",
            (Self::Google, "iw") => "he",
            (Self::Google, "jw") => "jv",
            (Self::Google, "tl") => "fil",
            _ => code,
        }
    }
}

pub(super) struct Picker {
    pub widget: gtk::DropDown,
    codes: Vec<String>,
    provider: Provider,
}

impl Picker {
    pub fn source(provider: Provider, saved_provider: Provider, saved: &str) -> Self {
        let code = if provider == saved_provider {
            saved
        } else {
            let canonical = saved_provider.canonical(saved.trim());
            saved_provider
                .languages()
                .find(|(_, code)| code.eq_ignore_ascii_case(canonical))
                .and_then(|(name, _)| provider.languages().find(|(other, _)| *other == name))
                .map_or("auto", |(_, code)| code)
        };
        Self::new(provider, code, "auto")
    }

    pub fn target(provider: Provider, saved: &str) -> Self {
        Self::new(
            provider,
            saved,
            if provider != Provider::Baidu {
                "zh-CN"
            } else {
                "zh"
            },
        )
    }

    fn new(provider: Provider, saved: &str, default: &str) -> Self {
        let source = default == "auto";
        let mut labels = Vec::new();
        let mut codes = Vec::new();
        if source {
            labels.push("Detect language");
            codes.push("auto".into());
        }
        for (name, code) in provider.languages() {
            labels.push(name);
            codes.push(code.to_owned());
        }
        let saved = saved.trim();
        let requested = if saved.is_empty() || saved.eq_ignore_ascii_case("auto") {
            default
        } else {
            provider.canonical(saved)
        };
        let legacy;
        let index = if let Some(i) = codes.iter().position(|c| c.eq_ignore_ascii_case(requested)) {
            // Preserve existing aliases until the user explicitly changes the language.
            if provider != Provider::Local
                && requested != saved
                && !saved.eq_ignore_ascii_case("auto")
            {
                codes[i] = saved.to_owned();
            }
            i
        } else {
            // Retain unlisted codes from older or manually edited configurations.
            legacy = format!("Saved language ({saved})");
            labels.push(&legacy);
            codes.push(saved.to_owned());
            codes.len() - 1
        };
        let widget = gtk::DropDown::new(
            Some(gtk::StringList::new(&labels)),
            Some(gtk::PropertyExpression::new(
                gtk::StringObject::static_type(),
                None::<gtk::Expression>,
                "string",
            )),
        );
        widget.set_enable_search(true);
        keep_scroll_on_page(&widget);
        widget.set_selected(index as u32);
        Self {
            widget,
            codes,
            provider,
        }
    }

    pub fn code(&self) -> String {
        self.codes
            .get(self.widget.selected() as usize)
            .cloned()
            .unwrap_or_default()
    }

    // Mirror explicit source changes only. A language unavailable on the other
    // provider falls back to detection there without erasing the original choice.
    pub fn sync_source_to(&self, other: &Self) {
        // Index 0 is detection in both lists. Compute the mapping once.
        let positions: Vec<u32> = std::iter::once(0)
            .chain(self.provider.languages().map(|(name, _)| {
                other
                    .provider
                    .languages()
                    .position(|(other_name, _)| name == other_name)
                    .map_or(0, |i| i as u32 + 1)
            }))
            .collect();
        let other = other.widget.downgrade();
        self.widget.connect_selected_notify(move |source| {
            if !source.parent().is_some_and(|row| row.get_visible()) {
                return;
            }
            if let Some(other) = other.upgrade() {
                let matching = positions
                    .get(source.selected() as usize)
                    .copied()
                    .unwrap_or(0);
                other.set_selected(matching);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn language_names_and_provider_codes_are_unambiguous() {
        let mut names = HashSet::new();
        for &(name, google, baidu) in LANGUAGES {
            assert!(names.insert(name), "Duplicate language {name}");
            assert!(!google.is_empty() || !baidu.is_empty());
        }
        for provider in [Provider::Google, Provider::Baidu, Provider::Local] {
            let mut codes = HashSet::from(["auto"]);
            for (_, code) in provider.languages() {
                assert!(codes.insert(code), "Duplicate language code {code}");
            }
        }
    }
}
