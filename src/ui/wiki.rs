//! The wiki's pages: all topics with a search, and each topic. The texts are in
//! wiki/, and ../wiki.rs reads them.

use super::{Fields, Page, View};
use crate::html::Html;
use crate::look::icon;
use crate::wiki::{self, Links, Topic};

pub fn page(v: &View, topic: &str, q: &Fields) -> Page {
    if topic.is_empty() {
        return Some((String::from("Wiki"), index(v, q.get("q"))));
    }
    let name = wiki::named(topic)?;
    let t = wiki::topic(name)?;
    Some((t.title.clone(), one(v, name, &t)))
}

fn search(out: &mut Html, v: &View, typed: &str) {
    out.fill("<form class=\"find-in\" action=\"{}/wiki\" role=\"search\">", &[&v.base]).raw(icon("search"));
    out.fill("<input name=\"q\" type=\"search\" aria-label=\"Search the wiki\" placeholder=\"What do you want to know?\" value=\"{}\" autocomplete=\"off\"></form>", &[typed]);
}

fn index(v: &View, wanted: &str) -> Html {
    let mut out = Html::new();
    out.raw("<section class=\"band wiki\"><h1>Wiki</h1>");
    search(&mut out, v, wanted);
    if !wanted.is_empty() {
        let found = wiki::find(wanted);
        if found.is_empty() {
            out.raw("<p class=\"lead\">Nothing about that. Try a single word, such as \u{201c}stake\u{201d}.</p>");
        } else {
            out.raw("<ul class=\"finds\">");
            for f in &found {
                let title = wiki::topic(f.topic).map_or(String::new(), |t| t.title);
                let place = if f.heading.is_empty() { String::new() } else { format!("#{}", wiki::anchor(f.heading)) };
                out.fill("<li><a href=\"{}/wiki/{}{}\"><b>{}</b>", &[&v.base, f.topic, &place, &title]);
                if !f.heading.is_empty() {
                    out.fill("<span>{}</span>", &[&wiki::printed(f.heading)]);
                }
                out.fill("</a><p>{}</p></li>", &[&f.words]);
            }
            out.raw("</ul>");
        }
        out.fill("<p><a href=\"{}/wiki\">All topics</a></p>", &[&v.base]);
    }
    if wanted.is_empty() {
        out.raw("<div class=\"shelves\">");
        for (group, topics) in wiki::groups() {
            out.fill("<section><h2>{}</h2><ul>", &[group]);
            for name in topics {
                if let Some(t) = wiki::topic(name) {
                    out.fill("<li><a href=\"{}/wiki/{}\"><b>{}</b><small>{}</small></a></li>", &[&v.base, name, &t.title, &wiki::first(t.about)]);
                }
            }
            out.raw("</ul></section>");
        }
        out.raw("</div>");
    }
    out.raw("</section>");
    out
}

fn one(v: &View, name: &str, t: &Topic) -> Html {
    let mut out = Html::new();
    let all: Vec<(&'static str, &'static str)> =
        wiki::groups().into_iter().flat_map(|(g, list)| list.into_iter().map(move |n| (g, n))).collect();
    let at = all.iter().position(|x| x.1 == name).unwrap_or(0);
    out.raw("<section class=\"band wiki reading\"><nav class=\"topics\" aria-label=\"Topics\">");
    for (group, topics) in wiki::groups() {
        out.fill("<h2>{}</h2><ul>", &[group]);
        for n in topics {
            let current = if n == name { "page" } else { "false" };
            let title = wiki::topic(n).map_or(String::new(), |t| t.title);
            out.fill("<li><a href=\"{}/wiki/{}\" aria-current=\"{}\">{}</a></li>", &[&v.base, n, current, &title]);
        }
        out.raw("</ul>");
    }
    out.fill("</nav><article><p class=\"way\"><a href=\"{}/wiki\">Wiki</a><span>{}</span></p><h1>{}</h1>", &[&v.base, all[at].0, &t.title]);
    out.add(&wiki::body(t, &Links::Pages { base: &v.base, owner: v.owner }));
    out.add(&practice(v, name));
    out.raw("<p class=\"onward\">");
    if at > 0 {
        step(&mut out, v, all[at - 1].1, "Before");
    }
    if at + 1 < all.len() {
        step(&mut out, v, all[at + 1].1, "Next");
    }
    out.raw("</p></article>");
    let headings = wiki::headings(t);
    if headings.len() > 1 {
        out.raw("<nav class=\"parts\" aria-label=\"On this page\"><h2>On this page</h2><ul>");
        for h in headings {
            out.fill("<li><a href=\"#{}\">{}</a></li>", &[&wiki::anchor(h), &wiki::printed(h)]);
        }
        out.raw("</ul></nav>");
    }
    out.raw("</section>");
    out
}

fn step(out: &mut Html, v: &View, name: &str, label: &str) {
    let title = wiki::topic(name).map_or(String::new(), |t| t.title);
    out.fill("<a href=\"{}/wiki/{}\"><small>{}</small>{}</a>", &[&v.base, name, label, &title]);
}

/// Days are short on a practice network, so what takes days needs a word there.
fn practice(v: &View, name: &str) -> Html {
    let mut out = Html::new();
    let day = v.node.chain.lock().unwrap().config.day;
    if day != 86_400 && matches!(name, "stake" | "validate" | "lend" | "meme" | "coins") {
        out.fill("<p class=\"warn\">This node is on a practice network. A day of staking takes {} seconds here, and a round of memes 14 of these days.</p>", &[
            &format!("{}", day),
        ]);
    }
    out
}
