use crate::media::{self, Declared};
use crate::origin::{Origin, Refusal};
use crate::reference;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    pub status: u16,
    pub locations: Vec<Vec<u8>>,
    pub content_types: Vec<Vec<u8>>,
    pub codings: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    NotAUrl,
    HostNotFound,
    Secure(String),
    Connection(Option<String>),
    TooManyRedirects(u8),
    Over,
    Timeout,
    BrokeOff(String),
    Request,
    Route,
}

pub trait Body {
    fn read(&mut self) -> Result<Vec<u8>, Fault>;
}

pub trait Chain {
    fn ask(&mut self, url: &str) -> Result<(Head, Box<dyn Body>), Fault>;
}

pub trait Fetch {
    fn begin(&self, url: &str) -> Box<dyn Chain>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Unreadable(u16),
    Neither,
    NoHost,
    UserInfo,
    Port,
    Unwritable,
    Unfetchable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    Fault(Fault),
    Redirect(Target),
}

pub struct Walked {
    pub head: Head,
    pub body: Box<dyn Body>,
    pub redirected: Option<String>,
}

pub fn walk(fetch: &dyn Fetch, url: &str, redirects: u8) -> Result<Walked, Ended> {
    let mut chain = fetch.begin(url);
    let mut current = url.to_owned();
    let mut followed = 0u8;
    loop {
        let (head, body) = chain.ask(&current).map_err(|fault| {
            if followed > 0 && fault == Fault::NotAUrl {
                Ended::Redirect(Target::Unfetchable)
            } else {
                Ended::Fault(fault)
            }
        })?;
        let redirect =
            redirects > 0 && (300..=399).contains(&head.status) && !head.locations.is_empty();
        if !redirect {
            return Ok(Walked {
                head,
                body,
                redirected: (followed > 0).then_some(current),
            });
        }
        if followed == redirects {
            return Err(Ended::Fault(Fault::TooManyRedirects(redirects)));
        }
        drop(body);
        let [location] = head.locations.as_slice() else {
            return Err(Ended::Redirect(Target::Unreadable(head.status)));
        };
        let Ok(location) = std::str::from_utf8(location) else {
            return Err(Ended::Redirect(Target::Unreadable(head.status)));
        };
        let resolved = reference::resolve(&current, location);
        current = Origin::target(&resolved).map_err(|refusal| {
            Ended::Redirect(match refusal {
                Refusal::Neither => Target::Neither,
                Refusal::NoHost => Target::NoHost,
                Refusal::UserInfo => Target::UserInfo,
                Refusal::Port => Target::Port,
                Refusal::Unwritable => Target::Unwritable,
                Refusal::Fragment(_) | Refusal::Name => Target::Unfetchable,
            })
        })?;
        followed += 1;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unfit {
    Status(u16),
    Coding(String),
    CodingUnreadable,
    Media(String),
    MediaUnreadable,
}

pub fn judge(head: &Head) -> Result<Declared, Unfit> {
    if !(200..=299).contains(&head.status) {
        return Err(Unfit::Status(head.status));
    }
    for field in &head.codings {
        let text = std::str::from_utf8(field).map_err(|_| Unfit::CodingUnreadable)?;
        for coding in text.split(',').map(str::trim) {
            if !coding.is_empty() && !coding.eq_ignore_ascii_case("identity") {
                return Err(Unfit::Coding(coding.to_owned()));
            }
        }
    }
    match media::declared_of(&head.content_types) {
        Ok(Declared::Refused(essence)) => Err(Unfit::Media(essence)),
        Ok(declared) => Ok(declared),
        Err(media::Unreadable) => Err(Unfit::MediaUnreadable),
    }
}

#[cfg(test)]
mod tests {
    use super::{Head, Unfit, judge};
    use crate::media::{Declared, ReadAs};

    fn head(status: u16, coding: &[&[u8]], content_type: &[&[u8]]) -> Head {
        Head {
            status,
            locations: Vec::new(),
            content_types: content_type.iter().map(|field| field.to_vec()).collect(),
            codings: coding.iter().map(|field| field.to_vec()).collect(),
        }
    }

    #[test]
    fn an_answer_is_judged_by_its_status_then_its_coding() {
        for status in [199, 300, 404] {
            assert_eq!(judge(&head(status, &[], &[])), Err(Unfit::Status(status)));
        }
        for status in [200, 299] {
            assert_eq!(judge(&head(status, &[], &[])), Ok(Declared::Unsaid));
        }
        for coding in ["gzip", "GZIP"] {
            assert_eq!(
                judge(&head(200, &[coding.as_bytes()], &[])),
                Err(Unfit::Coding(coding.to_owned()))
            );
        }
        for coding in [&[&b"identity"[..]][..], &[b"Identity"], &[]] {
            assert_eq!(judge(&head(200, coding, &[])), Ok(Declared::Unsaid));
        }
        assert_eq!(
            judge(&head(404, &[b"gzip"], &[])),
            Err(Unfit::Status(404)),
            "the status first"
        );
        assert_eq!(
            judge(&head(200, &[b"identity", b"gzip"], &[])),
            Err(Unfit::Coding("gzip".to_owned()))
        );
        assert_eq!(
            judge(&head(200, &[b"identity, GZip"], &[])),
            Err(Unfit::Coding("GZip".to_owned()))
        );
        assert_eq!(
            judge(&head(200, &[b"gz\xFFip"], &[])),
            Err(Unfit::CodingUnreadable)
        );
        assert_eq!(
            judge(&head(200, &[], &[b"Text/HTML ; charset=\xFF"])),
            Ok(Declared::Is(ReadAs::Html))
        );
        assert_eq!(
            judge(&head(200, &[], &[b"image/png; x=\xFF"])),
            Err(Unfit::Media("image/png".to_owned()))
        );
        assert_eq!(
            judge(&head(200, &[], &[b"\xFF/png"])),
            Err(Unfit::MediaUnreadable)
        );
        assert_eq!(
            judge(&head(200, &[], &[b"text/html", b"text/plain"])),
            Err(Unfit::MediaUnreadable)
        );
    }
}
