use crate::text;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    Url(String),
    Document(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    NoHost,
    UserInfo,
    Port,
    Fragment(String),
    Unwritable,
    Neither,
    Name,
}

pub const SCHEMES: [&str; 2] = ["https://", "http://"];

pub fn is_url(bytes: &[u8]) -> bool {
    SCHEMES
        .iter()
        .any(|scheme| bytes.starts_with(scheme.as_bytes()))
}

pub fn is_https(url: &str) -> bool {
    let https = SCHEMES[0];
    url.get(..https.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(https))
}

fn unwritable(character: char) -> bool {
    character.is_whitespace() || character.is_control() || matches!(character, '"' | '\\')
}

fn port_of(authority: &str) -> Result<(), Refusal> {
    let after_host = if authority.starts_with('[') {
        let Some(end) = authority.find(']') else {
            return Err(Refusal::NoHost);
        };
        let after = &authority[end + 1..];
        if !after.is_empty() && !after.starts_with(':') {
            return Err(Refusal::NoHost);
        }
        after
    } else {
        authority.find(':').map_or("", |at| &authority[at..])
    };
    let host_is_empty = authority.starts_with(':');
    if host_is_empty {
        return Err(Refusal::NoHost);
    }
    let Some(port) = after_host.strip_prefix(':') else {
        return Ok(());
    };
    let digits = (1..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit());
    if digits
        && port
            .parse::<u32>()
            .is_ok_and(|number| (1..=65535).contains(&number))
    {
        Ok(())
    } else {
        Err(Refusal::Port)
    }
}

impl Origin {
    pub fn url(text: &str) -> Result<Self, Refusal> {
        let rest = SCHEMES
            .iter()
            .find_map(|scheme| text.strip_prefix(scheme))
            .ok_or(Refusal::Neither)?;
        let authority = rest.find(['/', '?', '#']).map_or(rest, |end| &rest[..end]);
        if authority.is_empty() {
            return Err(Refusal::NoHost);
        }
        if authority.contains('@') {
            return Err(Refusal::UserInfo);
        }
        port_of(authority)?;
        if let Some((_, fragment)) = text.split_once('#') {
            return Err(Refusal::Fragment(fragment.to_owned()));
        }
        if text.chars().any(unwritable) {
            return Err(Refusal::Unwritable);
        }
        Ok(Self::Url(text.to_owned()))
    }

    pub fn target(text: &str) -> Result<String, Refusal> {
        let text = text.split_once('#').map_or(text, |(before, _)| before);
        let (scheme, rest) = text.split_once(':').ok_or(Refusal::Neither)?;
        if !SCHEMES
            .iter()
            .any(|known| scheme.eq_ignore_ascii_case(known.trim_end_matches("://")))
        {
            return Err(Refusal::Neither);
        }
        let rest = rest.strip_prefix("//").ok_or(Refusal::NoHost)?;
        let authority = rest.find(['/', '?']).map_or(rest, |end| &rest[..end]);
        if authority.is_empty() {
            return Err(Refusal::NoHost);
        }
        if authority.contains('@') {
            return Err(Refusal::UserInfo);
        }
        port_of(authority)?;
        if text.chars().any(unwritable) {
            return Err(Refusal::Unwritable);
        }
        Ok(text.to_owned())
    }

    pub fn document(name: &str) -> Result<Self, Refusal> {
        if text::is_blank(name)
            || name
                .chars()
                .any(|c| c.is_control() || matches!(c, '"' | '\\'))
        {
            return Err(Refusal::Name);
        }
        Ok(Self::Document(name.to_owned()))
    }

    pub fn parse(text: &str) -> Result<Self, Refusal> {
        if SCHEMES.iter().any(|scheme| text.starts_with(scheme)) {
            Self::url(text)
        } else if let Some(name) = text.strip_prefix("doc:") {
            Self::document(name)
        } else {
            Err(Refusal::Neither)
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        if let Some(url) = label.strip_prefix("url:") {
            Self::url(url).ok()
        } else {
            Self::document(label.strip_prefix("doc:")?).ok()
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Url(url) => format!("url:{url}"),
            Self::Document(name) => format!("doc:{name}"),
        }
    }

    pub fn frontmatter(&self) -> String {
        match self {
            Self::Url(url) => format!("\"url: {url}\""),
            Self::Document(name) => format!("\"doc: {name}\""),
        }
    }

    pub fn shown(&self) -> String {
        match self {
            Self::Url(url) => url.clone(),
            Self::Document(name) => format!("doc:{name}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Origin, Refusal};

    #[test]
    fn an_origins_label_and_its_frontmatter_value_differ_by_one_space() {
        let url = Origin::parse("https://Example.org/Garden/beds").expect("a URL");
        assert_eq!(url.label(), "url:https://Example.org/Garden/beds");
        assert_eq!(
            url.frontmatter(),
            "\"url: https://Example.org/Garden/beds\""
        );
        assert_eq!(url.shown(), "https://Example.org/Garden/beds");
        let document = Origin::parse("doc:Shed manual").expect("a name");
        assert_eq!(document.label(), "doc:Shed manual");
        assert_eq!(document.frontmatter(), "\"doc: Shed manual\"");
        assert_eq!(document.shown(), "doc:Shed manual");
        assert_eq!(Origin::url("https://Example.org/Garden/beds"), Ok(url));
    }

    #[test]
    fn a_url_with_no_host_a_user_name_a_fragment_or_a_bad_character_is_refused_with_its_reason() {
        for (text, refusal) in [
            ("https://", Refusal::NoHost),
            ("http:///beds", Refusal::NoHost),
            ("https://?a=b", Refusal::NoHost),
            ("https://#top", Refusal::NoHost),
            ("https://me@example.org/", Refusal::UserInfo),
            ("https://me:pw@example.org/", Refusal::UserInfo),
            ("https://@example.org", Refusal::UserInfo),
            ("http://127.0.0.1:65536/page", Refusal::Port),
            ("http://example.org:/x", Refusal::Port),
            ("http://example.org:80a/x", Refusal::Port),
            ("http://example.org:0/x", Refusal::Port),
            ("http://example.org:123456/x", Refusal::Port),
            ("http://[::1]x:65536/page", Refusal::NoHost),
            ("http://[::1]x/page", Refusal::NoHost),
            ("http://[::1]:65536/page", Refusal::Port),
            (
                "https://example.org/a#frag",
                Refusal::Fragment("frag".to_owned()),
            ),
            ("https://example.org/a#", Refusal::Fragment(String::new())),
            (
                "https://example.org/a#b c",
                Refusal::Fragment("b c".to_owned()),
            ),
            ("https://example.org/a b", Refusal::Unwritable),
            ("https://example.org/a\tb", Refusal::Unwritable),
            ("https://example.org/a\nb", Refusal::Unwritable),
            ("https://example.org/a\"b", Refusal::Unwritable),
            ("https://example.org/a\\b", Refusal::Unwritable),
            ("https://exa mple.org/", Refusal::Unwritable),
        ] {
            assert_eq!(Origin::url(text), Err(refusal.clone()), "{text:?}");
            assert_eq!(Origin::parse(text), Err(refusal), "{text:?}");
        }
        for text in [
            "https://example.org/@me/post",
            "https://example.org/a?x=@y",
            "http://[::1]:8080/x",
            "http://[::1]/x",
            "http://[::1]:8080/page",
            "http://127.0.0.1:9/a",
        ] {
            assert_eq!(
                Origin::url(text),
                Ok(Origin::Url(text.to_owned())),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_redirects_target_is_judged_as_a_typed_url_is() {
        for (text, refusal) in [
            ("ftp://example.org/x", Refusal::Neither),
            ("http:g", Refusal::NoHost),
            ("http:///x", Refusal::NoHost),
            ("https://me:secret@example.org/x", Refusal::UserInfo),
            ("http://example.org:65536/x", Refusal::Port),
            ("http://example.org:/x", Refusal::Port),
            ("http://[::1]x:65536/page", Refusal::NoHost),
            ("http://example.org/a b", Refusal::Unwritable),
        ] {
            assert_eq!(Origin::target(text), Err(refusal), "{text:?}");
        }
        assert_eq!(
            Origin::target("HTTPS://example.org/x"),
            Ok("HTTPS://example.org/x".to_owned())
        );
        assert_eq!(
            Origin::target("http://example.org/x#part"),
            Ok("http://example.org/x".to_owned())
        );
    }

    #[test]
    fn an_origin_is_a_url_or_doc_and_a_name_of_one_line() {
        for text in [
            "example.org/x",
            "ftp://x",
            "HTTP://x",
            "",
            "docs:x",
            "Doc:x",
        ] {
            assert_eq!(Origin::parse(text), Err(Refusal::Neither), "{text:?}");
        }
        for text in [
            "doc:", "doc:  ", "doc:\t", "doc:a\"b", "doc:a\\b", "doc:a\nb", "doc:a\rb",
        ] {
            assert_eq!(Origin::parse(text), Err(Refusal::Name), "{text:?}");
        }
        assert_eq!(
            Origin::parse("doc:Shed manual"),
            Ok(Origin::Document("Shed manual".to_owned()))
        );
        assert_eq!(
            Origin::parse("doc: spaced "),
            Ok(Origin::Document(" spaced ".to_owned()))
        );
        assert_eq!(
            Origin::parse("doc:https://example.org/#x"),
            Ok(Origin::Document("https://example.org/#x".to_owned()))
        );
    }
}
