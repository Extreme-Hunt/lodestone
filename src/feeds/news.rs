//! Jagex's and Steam's news feeds (RSS 2.0).

use std::borrow::Cow;

use roxmltree::{Document, Node};
use url::Url;

/// One feed is far below this. Steam's contains whole articles.
pub const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// One large story and at most twelve cards.
pub const MAX_POSTS: usize = 13;
const MAX_TITLE: usize = 200;
const MAX_SUMMARY: usize = 200;
const PICTURE_HOSTS: [&str; 3] = [".runescape.com", ".jagex.com", ".steamstatic.com"];

#[derive(Debug, Clone, PartialEq)]
pub struct Post {
    pub title: String,
    /// One or two sentences; empty when the feed has none, or a whole article.
    pub summary: String,
    /// Such as "21 December 2026"; empty when the feed's date is unreadable.
    pub date: String,
    pub link: Url,
    pub picture: Option<Url>,
}

/// The newest posts first, as the feed has them. A post without a title or a
/// safe link is left out. `None` when this isn't a feed or has no usable post.
pub fn parse(bytes: &[u8]) -> Option<Vec<Post>> {
    let text = decode(bytes);
    let feed = Document::parse(&text).ok()?;
    let posts: Vec<Post> = feed
        .descendants()
        .filter(|n| n.has_tag_name("item"))
        .filter_map(post)
        .take(MAX_POSTS)
        .collect();
    (!posts.is_empty()).then_some(posts)
}

/// Jagex says ISO-8859-1, Steam UTF-8.
fn decode(bytes: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.into(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

fn post(item: Node<'_, '_>) -> Option<Post> {
    let child = |name: &str| item.children().find(|n| n.has_tag_name(name));
    let text = |name: &str| child(name).and_then(|n| n.text()).unwrap_or_default();
    // One line, whatever white space the feed has in it.
    let line = |name: &str| text(name).split_whitespace().collect::<Vec<_>>().join(" ");
    let title: String = line("title").chars().take(MAX_TITLE).collect();
    if title.is_empty() {
        return None;
    }
    // Steam sends the article itself, with its layout.
    let is_short = |text: &String| !text.contains('<') && text.chars().count() <= MAX_SUMMARY;
    Some(Post {
        title,
        summary: Some(line("description"))
            .filter(is_short)
            .unwrap_or_default(),
        date: long_date(text("pubDate")).unwrap_or_default(),
        link: web_address(text("link"))?,
        picture: child("enclosure")
            .and_then(|n| n.attribute("url"))
            .and_then(web_address)
            .filter(is_known_host),
    })
}

fn web_address(text: &str) -> Option<Url> {
    Url::parse(text.trim())
        .ok()
        .filter(|url| url.scheme() == "https")
}

/// Pictures load by themselves, so only from who Lodestone says it talks to.
fn is_known_host(url: &Url) -> bool {
    let known = |host: &str| PICTURE_HOSTS.iter().any(|known| host.ends_with(known));
    url.host_str().is_some_and(known)
}

/// "Mon, 21 Dec 2026 00:00:00 GMT" becomes "21 December 2026".
fn long_date(text: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let mut words = text.split_whitespace().skip(1);
    let day: u8 = words
        .next()?
        .parse()
        .ok()
        .filter(|d| (1..=31).contains(d))?;
    let short = words.next().filter(|m| m.len() == 3)?;
    let month = MONTHS.iter().find(|m| m.starts_with(short))?;
    let year: u16 = words.next()?.parse().ok()?;
    Some(format!("{day} {month} {year}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(items: &str) -> String {
        format!("<?xml version=\"1.0\"?><rss><channel><title>Feed</title>{items}</channel></rss>")
    }

    #[test]
    fn reads_what_jagex_and_steam_send() {
        let posts = parse(
            feed(
                "<item><title>Free Trial &amp;\n More &#8217;26</title>\
                 <enclosure type='image/png' length='0' url='https://cdn.runescape.com/a.png' />\
                 <description>\nPlay for free &#8211;\n this weekend.\n</description>\
                 <link>https://secure.runescape.com/m=news/a?oldschool=1</link>\
                 <pubDate>Mon, 07 Dec 2026 00:00:00 GMT</pubDate></item>\
                 <item><title>Update | 1.1</title>\
                 <description><![CDATA[<p>A whole article</p>]]></description>\
                 <link><![CDATA[https://store.steampowered.com/news/app/1/view/2]]></link>\
                 <pubDate>Fri, 18 Dec 2026 16:18:39 +0000</pubDate></item>",
            )
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(posts[0].title, "Free Trial & More ’26");
        assert_eq!(posts[0].summary, "Play for free – this weekend.");
        assert_eq!(posts[1].summary, "");
        assert_eq!(posts[0].date, "7 December 2026");
        assert_eq!(
            posts[0].picture.as_ref().unwrap().as_str(),
            "https://cdn.runescape.com/a.png"
        );
        assert_eq!(posts[1].date, "18 December 2026");
        assert_eq!(posts[1].link.path(), "/news/app/1/view/2");
        assert_eq!(posts[1].picture, None);
    }

    #[test]
    fn unsafe_or_empty_posts_are_left_out() {
        let item = |title: &str, link: &str| {
            format!("<item><title>{title}</title><link>{link}</link></item>")
        };
        let text = feed(
            &[
                item("a", "file:///C:/Windows/System32/calc.exe"),
                item("b", "javascript:alert(1)"),
                item("c", "http://example.com/"),
                item("d", "not a link"),
                item(" ", "https://example.com/"),
                item("good", "https://example.com/"),
            ]
            .concat(),
        );
        let posts = parse(text.as_bytes()).unwrap();
        assert_eq!(posts.len(), 1);
        assert_eq!(
            (posts[0].title.as_str(), posts[0].date.as_str()),
            ("good", "")
        );
        assert_eq!(
            parse(feed(&item("a", "http://x.example/")).as_bytes()),
            None
        );
    }

    #[test]
    fn long_feeds_and_titles_are_cut() {
        let item = format!(
            "<item><title>{}</title><link>https://example.com/</link></item>",
            "é".repeat(500)
        );
        let posts = parse(feed(&item.repeat(40)).as_bytes()).unwrap();
        assert_eq!(posts.len(), MAX_POSTS);
        assert_eq!(posts[0].title.chars().count(), MAX_TITLE);
    }

    #[test]
    fn latin1_is_understood() {
        let mut bytes =
            feed("<item><title>Caf@</title><link>https://example.com/</link></item>").into_bytes();
        let at = bytes.iter().position(|&b| b == b'@').unwrap();
        bytes[at] = 0xE9;
        assert_eq!(parse(&bytes).unwrap()[0].title, "Café");
    }

    #[test]
    fn rubbish_is_refused_without_a_panic() {
        let bomb = "<!DOCTYPE x [<!ENTITY a \"aaaa\">]><rss><item><title>&a;</title></item></rss>";
        for bytes in [&b""[..], b"<html>", b"{}", b"\xff\xfe\x00", bomb.as_bytes()] {
            assert_eq!(parse(bytes), None);
        }
    }

    #[test]
    fn dates() {
        for (text, want) in [
            ("Tue, 1 May 2027 10:00:00 GMT", Some("1 May 2027")),
            ("Tue, 32 May 2027", None),
            ("Tue, 1 Ma 2027", None),
            ("Tue, 1 Mai 2027", None),
            ("", None),
        ] {
            assert_eq!(long_date(text).as_deref(), want, "{text}");
        }
    }

    #[test]
    #[ignore = "asks Jagex and Steam"]
    fn live_news_and_notices() {
        use crate::clients::download::{HttpWeb, Web};
        for game in crate::feeds::Game::ALL {
            let get = |url: &str| {
                let url = Url::parse(url).unwrap();
                HttpWeb::without_redirects()
                    .get(&url, MAX_BYTES, &|_| {})
                    .unwrap()
                    .body
            };
            let posts = parse(&get(game.news_feed())).unwrap();
            assert!(posts.iter().all(|p| !p.date.is_empty()), "{posts:?}");
            assert!(posts.iter().any(|p| p.picture.is_some()));
            crate::feeds::notice::parse(&get(game.notice()), None).unwrap();
        }
    }
}
