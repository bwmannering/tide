//! Ways out: copies of the whole journal that other apps can read. Nothing here changes the journal.

use crate::{kind_of, made_lines, pieces, target, Kind, Note, Vault};
use base64::{engine::general_purpose::STANDARD, Engine};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Format {
    Folder,
    Markdown,
    Page,
    Json,
}

pub const FORMATS: [(Format, &str, &str); 4] = [
    (Format::Folder, "Markdown folder", "One file per day and page. Opens in Obsidian and most note apps."),
    (Format::Markdown, "One Markdown file", "Everything in order in a single file. Good for pasting anywhere."),
    (Format::Page, "Web page", "A clean page to read, share or print. Choose Save as PDF when printing."),
    (Format::Json, "JSON", "Structured data with dates, people and tags, for other apps and scripts."),
];

/// Days in order, then pages. Empty ones are left out.
fn ordered(vault: &Vault) -> Vec<&Note> {
    let mut notes: Vec<&Note> = vault.notes.values().filter(|n| !n.text.trim().is_empty()).collect();
    notes.sort_by_key(|n| (n.day.is_none(), n.day, n.title.to_lowercase()));
    notes
}

fn heading(note: &Note) -> String {
    note.day.map_or(note.title.clone(), |d| d.format("%A, %B %-d, %Y").to_string())
}

/// Writes an export into `into` under a new name and returns where it went and how many notes it holds.
pub fn export(vault: &Vault, format: Format, into: &Path) -> io::Result<(PathBuf, usize)> {
    let notes = ordered(vault);
    let stamp = chrono::Local::now().format("%Y-%m-%d %H%M%S");
    let end = match format {
        Format::Folder => "",
        Format::Markdown => ".md",
        Format::Page => ".html",
        Format::Json => ".json",
    };
    fs::create_dir_all(into)?;
    let out = into.join(format!("Tide {stamp}{end}"));
    match format {
        Format::Folder => {
            for note in &notes {
                let from = vault.path(&note.title);
                let to = out.join(from.strip_prefix(&vault.dir).unwrap_or(&from));
                fs::create_dir_all(to.parent().unwrap_or(&out))?;
                fs::write(to, &note.text)?;
            }
            // The days they were made go along, as the new files have dates of their own.
            let mut made: Vec<_> = notes.iter().filter_map(|n| Some((vault.made(&n.title)?, n.title.clone()))).collect();
            made.sort();
            if !made.is_empty() {
                fs::write(out.join("made.txt"), made_lines(&made))?;
            }
            for photo in fs::read_dir(vault.dir.join("photos")).into_iter().flatten().flatten() {
                fs::create_dir_all(out.join("photos"))?;
                fs::copy(photo.path(), out.join("photos").join(photo.file_name()))?;
            }
        }
        Format::Markdown => {
            let all: Vec<String> = notes.iter().map(|n| format!("# {}\n\n{}\n", heading(n), n.text.trim_end())).collect();
            fs::write(&out, all.join("\n"))?;
        }
        Format::Page => fs::write(&out, page(vault, &notes))?,
        Format::Json => fs::write(&out, json(vault, &notes))?,
    }
    Ok((out, notes.len()))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

const STYLE: &str = "body{max-width:42rem;margin:3rem auto;padding:0 1rem;font:17px/1.65 Literata,Georgia,serif;color:#21414c}h2{margin-top:3rem;font-size:1.4rem}h2,h3,h4,h5,h6{break-after:avoid;line-height:1.3}b{color:#1a6b5a;font-weight:600}img{max-width:100%;border-radius:8px}blockquote{margin:1rem 0;padding-left:1rem;border-left:3px solid #cdbf9f;color:#44616a}code{font:.88em ui-monospace,Consolas,monospace;background:#f0eadb;border-radius:4px;padding:.1em .3em}pre{background:#f0eadb;border-radius:8px;padding:.8rem 1rem;line-height:1.5;white-space:pre-wrap;overflow-wrap:anywhere}pre code{padding:0}hr{border:0;border-top:1px solid #cdbf9f;margin:2rem 0}li:has(>input){list-style:none;margin-left:-1.4rem}@media print{body{margin:0 auto}}";

fn page(vault: &Vault, notes: &[&Note]) -> String {
    let name = escape(&vault.dir.file_name().unwrap_or_default().to_string_lossy());
    let mut out = format!("<!doctype html>\n<meta charset=\"utf-8\">\n<title>{name}</title>\n<style>{STYLE}</style>\n<h1>{name}</h1>\n");
    for note in notes {
        out += &format!("<h2>{}</h2>\n", escape(&heading(note)));
        out += &html(vault, &note.text);
    }
    out
}

/// A note's Markdown as a web page shows it, read the same way the writing area reads it.
fn html(vault: &Vault, text: &str) -> String {
    // A line of dashes is a divider here, never an underline for the words above it.
    let mut source = String::new();
    for line in text.lines() {
        let bare = line.trim();
        if !bare.is_empty() && (bare.bytes().all(|b| b == b'-') || bare.bytes().all(|b| b == b'=')) {
            source.push('\n');
        }
        source += line;
        source.push('\n');
    }
    let mut events: Vec<Event> = Vec::new();
    let mut words = String::new();
    let mut code = false;
    for event in Parser::new_ext(&source, Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS) {
        match event {
            Event::Text(t) | Event::Html(t) | Event::InlineHtml(t) => {
                words += &t;
                continue;
            }
            _ if !words.is_empty() => {
                let mut done = String::new();
                for (kind, piece) in pieces(&words) {
                    if code || matches!(kind, Kind::Plain | Kind::Heading) {
                        done += &escape(piece);
                    } else {
                        done += &format!("<b>{}</b>", escape(&target(piece)));
                    }
                }
                events.push(Event::Html(done.into()));
                words.clear();
            }
            _ => {}
        }
        let down = |l: HeadingLevel| HeadingLevel::try_from((l as usize + 2).min(6)).unwrap_or(HeadingLevel::H6);
        events.push(match event {
            Event::SoftBreak => Event::HardBreak,
            Event::Start(Tag::Heading { level, .. }) => Event::Start(Tag::Heading { level: down(level), id: None, classes: Vec::new(), attrs: Vec::new() }),
            Event::End(TagEnd::Heading(level)) => Event::End(TagEnd::Heading(down(level))),
            Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)) => Event::Start(Tag::Paragraph),
            Event::Start(Tag::CodeBlock(kind)) => {
                code = true;
                Event::Start(Tag::CodeBlock(kind))
            }
            Event::End(TagEnd::CodeBlock) if !code => Event::End(TagEnd::Paragraph),
            Event::End(TagEnd::CodeBlock) => {
                code = false;
                Event::End(TagEnd::CodeBlock)
            }
            Event::Start(Tag::Link { link_type, dest_url, title, id }) => {
                let safe = ["http://", "https://", "mailto:"].iter().any(|s| dest_url.starts_with(s));
                Event::Start(Tag::Link { link_type, dest_url: if safe { dest_url } else { "#".into() }, title, id })
            }
            // The page stands alone, so photos go inside it.
            Event::Start(Tag::Image { link_type, dest_url, title, id }) => {
                let file = dest_url.rsplit('/').next().unwrap_or("").to_string();
                let dest_url = match fs::read(vault.dir.join("photos").join(&file)) {
                    Ok(data) => format!("data:image/{};base64,{}", file.rsplit('.').next().unwrap_or("").replace("jpg", "jpeg"), STANDARD.encode(data)).into(),
                    Err(_) => dest_url,
                };
                Event::Start(Tag::Image { link_type, dest_url, title, id })
            }
            other => other,
        });
    }
    let mut out = String::new();
    pulldown_cmark::html::push_html(&mut out, events.into_iter());
    out
}

fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            c if (c as u32) < 32 => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}

fn json(vault: &Vault, notes: &[&Note]) -> String {
    let rows: Vec<String> = notes
        .iter()
        .map(|note| {
            let mut lists: [Vec<String>; 3] = Default::default();
            for (kind, piece) in pieces(&note.text) {
                if !matches!(kind, Kind::Plain | Kind::Heading) {
                    let name = target(piece);
                    let list = match kind_of(&name) {
                        Kind::Person => &mut lists[0],
                        Kind::Tag => &mut lists[1],
                        _ => &mut lists[2],
                    };
                    let name = quote(name.trim_start_matches(['@', '#']));
                    if !list.contains(&name) {
                        list.push(name);
                    }
                }
            }
            let date = note.day.map_or("null".to_string(), |d| quote(&d.to_string()));
            let made = vault.made(&note.title).map_or("null".to_string(), |d| quote(&d.to_string()));
            let folder = quote(vault.folder(&note.title));
            let [people, tags, links] = lists.map(|l| l.join(", "));
            format!(
                "  {{\"title\": {}, \"date\": {date}, \"made\": {made}, \"folder\": {folder}, \"text\": {}, \"people\": [{people}], \"tags\": [{tags}], \"links\": [{links}]}}",
                quote(&note.title),
                quote(&note.text)
            )
        })
        .collect();
    format!("[\n{}\n]\n", rows.join(",\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_pages_show_markdown_finished() {
        let dir = std::env::temp_dir().join(format!("tide-html-{}", std::process::id()));
        let photo = crate::add_photo(&dir.join("photos"), "png", b"hi").unwrap();
        let vault = Vault::new(&dir);
        let out = html(&vault, &format!("# Big\nsome **bold** and *soft* [[Lab]]\nnext\n---\n- [x] done\n\n> said\n\n![](../photos/{photo})\n\n    far in\n\n[x](javascript:no) <script>"));
        for part in ["<h3>Big</h3>", "<strong>bold</strong> and <em>soft</em> <b>Lab</b><br />\nnext", "<hr />", "checked=\"\"", "<blockquote>", "data:image/png;base64,aGk=", "<p>far in", "href=\"#\"", "&lt;script&gt;"] {
            assert!(out.contains(part), "{part} is not in {out}");
        }
        let mut vault = vault;
        vault.put("2026-12-28", "hi");
        let (to, _) = export(&vault, Format::Folder, &dir.join("to")).unwrap();
        assert_eq!(fs::read(to.join("photos").join(photo)).unwrap(), b"hi");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_export_holds_every_note() {
        let dir = std::env::temp_dir().join(format!("journal-export-{}", std::process::id()));
        let mut vault = Vault::new(&dir.join("from"));
        vault.put("2026-12-28", "Said \"hi\" to @mom <b> & [[Candy Shop]]\n\n#idea é\tend");
        vault.put("Candy Shop", "# Plan\nwicks");
        vault.set_folder("Candy Shop", "Work/Old");
        let today = chrono::Local::now().date_naive();
        vault.put("2026-12-29", "   ");
        for (format, _, _) in FORMATS {
            let (out, n) = export(&vault, format, &dir.join("to")).unwrap();
            assert_eq!(n, 2);
            if format == Format::Folder {
                let (back, bad) = Vault::load(&out);
                assert!(bad.is_empty());
                assert_eq!(back.text("2026-12-28"), vault.text("2026-12-28"));
                assert_eq!(back.text("Candy Shop"), "# Plan\nwicks");
                assert_eq!(fs::read_to_string(out.join("made.txt")).unwrap(), format!("{today} Candy Shop\n"));
                continue;
            }
            let text = fs::read_to_string(out).unwrap();
            match format {
                Format::Page => assert!(text.contains("to <b>@mom</b> &lt;b&gt; &amp; <b>Candy Shop</b>")),
                Format::Json => assert!(text.contains(&format!(r#""title": "Candy Shop", "date": null, "made": "{today}", "folder": "Work/Old", "#)) && text.contains(r#""made": null, "folder": "", "text": "Said \"hi\" to @mom <b> & [[Candy Shop]]\n\n#idea é\tend", "people": ["mom"], "tags": ["idea"], "links": ["Candy Shop"]"#)),
                _ => assert!(text.starts_with("# Monday, December 28, 2026\n\nSaid") && text.contains("# Candy Shop\n\n# Plan")),
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
