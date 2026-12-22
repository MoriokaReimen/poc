//! Turns the HTML of a description into plain text.

use html_escape::decode_html_entities;

use crate::widgets::clean;

/// Returns the text of `html` with a `\n` between two rows (episode-description FR-11 to FR-17).
///
/// Tags, comments, scripts and styles are left out, block tags make new rows, and character
/// references become their characters. Each row is in the form in which it is shown (C-26). The
/// result is empty when `html` holds no text. Any input is accepted, also broken HTML.
pub(super) fn plain_text(html: &str) -> String {
    let has_rows = Tokens(html).any(|token| match token {
        Token::Tag { name, .. } => Tag::new(name) != Tag::Other,
        Token::Text(_) => false,
    });
    let mut rows = Rows::default();
    for token in Tokens(html) {
        match token {
            Token::Tag { name, is_end } => rows.tag(Tag::new(name), is_end),
            Token::Text(text) => rows.text(text, !has_rows),
        }
    }
    rows.end_row();
    rows.text
}

/// A part of HTML.
enum Token<'a> {
    /// Text with character references.
    Text(&'a str),
    /// A tag, or a comment, whose name is empty.
    Tag { name: &'a str, is_end: bool },
}

/// The tokens of HTML, without the content of scripts and styles (FR-11). A part that does not end,
/// such as a comment, goes on to the end of the HTML.
struct Tokens<'a>(&'a str);

impl<'a> Tokens<'a> {
    /// Takes the next `length` bytes.
    fn take(&mut self, length: usize) -> &'a str {
        let (taken, rest) = self.0.split_at(length);
        self.0 = rest;
        taken
    }

    /// Takes the content of a script or style, up to the end tag with this `name`.
    fn skip_content(&mut self, name: &str) {
        let html = self.0;
        let mut ends = html.match_indices("</").map(|(index, _)| index);
        let end = ends.find(|index| tag_name(&html[index + 2..]).eq_ignore_ascii_case(name));
        self.take(end.unwrap_or(html.len()));
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let html = self.0;
        let Some(markup) = html.strip_prefix('<') else {
            let length = html.find('<').unwrap_or(html.len());
            return (length > 0).then(|| Token::Text(self.take(length)));
        };
        if !markup.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!')) {
            return Some(Token::Text(self.take(1)));
        }
        if let Some(comment) = markup.strip_prefix("!--") {
            // The start and the end may share their dashes, as in `<!-->`.
            let end = markup[1..].find("-->").map(|index| index + 5);
            self.take(end.unwrap_or(comment.len() + 4));
            return Some(Token::Tag {
                name: "",
                is_end: false,
            });
        }
        self.take(1 + tag_length(markup));
        let is_end = markup.starts_with('/');
        let name = tag_name(markup.strip_prefix('/').unwrap_or(markup));
        let has_text = ["script", "style"]
            .iter()
            .any(|n| name.eq_ignore_ascii_case(n));
        if has_text && !is_end {
            self.skip_content(name);
        }
        Some(Token::Tag { name, is_end })
    }
}

/// The name at the start of `tag`, which begins after `<` or `</`.
fn tag_name(tag: &str) -> &str {
    let end = tag.find(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>'));
    &tag[..end.unwrap_or(tag.len())]
}

/// The bytes of the tag at the start of `tag`, which begins after `<`, with the `>`. A `>` in a
/// quoted value of an attribute does not end it.
fn tag_length(tag: &str) -> usize {
    let mut quote = None;
    let mut last = b' ';
    for (index, byte) in tag.bytes().enumerate() {
        if quote.is_none() && byte == b'>' {
            return index + 1;
        }
        quote = match quote {
            Some(open) => Some(open).filter(|open| *open != byte),
            None => opened_quote(last, byte),
        };
        if !byte.is_ascii_whitespace() {
            last = byte;
        }
    }
    tag.len()
}

/// Returns `byte` if it is a quote that begins the value of an attribute, which is so after a `=`.
fn opened_quote(last: u8, byte: u8) -> Option<u8> {
    (last == b'=' && matches!(byte, b'"' | b'\'')).then_some(byte)
}

/// What a tag does to the rows (FR-12, FR-13).
#[derive(Clone, Copy, PartialEq)]
enum Tag {
    /// Starts a new row.
    Break,
    /// Is on rows of its own.
    Block,
    /// Is on rows of its own, with a bullet.
    Item,
    /// Has an empty row before and after it.
    Paragraph,
    /// Is a paragraph that holds items.
    List,
    /// Does nothing.
    Other,
}

impl Tag {
    fn new(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "br" => Self::Break,
            "div" | "tr" => Self::Block,
            "li" => Self::Item,
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" => Self::Paragraph,
            "ul" | "ol" => Self::List,
            _ => Self::Other,
        }
    }
}

/// Puts rows together.
#[derive(Default)]
struct Rows {
    /// The finished rows.
    text: String,
    /// The current row, as it is in the HTML.
    row: String,
    /// Whether an empty row comes before the next one.
    has_gap: bool,
    /// Whether the next row begins an item.
    has_bullet: bool,
}

impl Rows {
    /// Adds `text`, whose line breaks start a new row if `has_line_breaks` is set (FR-14).
    fn text(&mut self, text: &str, has_line_breaks: bool) {
        if !has_line_breaks {
            self.row.push_str(&decode_html_entities(text));
            return;
        }
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                self.line_break();
            }
            self.row.push_str(&decode_html_entities(line));
        }
    }

    fn tag(&mut self, tag: Tag, is_end: bool) {
        match tag {
            Tag::Other => return,
            Tag::Break => {
                // XHTML has an end tag for each `br`.
                if !is_end {
                    self.line_break();
                }
                return;
            }
            Tag::Block | Tag::Item | Tag::Paragraph | Tag::List => self.end_row(),
        };
        if tag == Tag::Item {
            self.has_bullet = !is_end;
        }
        if tag == Tag::List && is_end {
            self.has_bullet = false;
        }
        if matches!(tag, Tag::Paragraph | Tag::List) {
            self.add_gap();
        }
    }

    /// Starts a new row, also after an empty one.
    fn line_break(&mut self) {
        if !self.end_row() {
            self.add_gap();
        }
    }

    /// Puts an empty row before the next one, unless that is the one of a bullet.
    fn add_gap(&mut self) {
        self.has_gap |= !self.has_bullet;
    }

    /// Ends the current row, and returns whether it has text. Otherwise it is left out.
    fn end_row(&mut self) -> bool {
        // Here and not for each text, because a mark may follow its letter as a reference.
        let row = clean(&std::mem::take(&mut self.row));
        let words = row.split([' ', '\u{a0}']).filter(|word| !word.is_empty());
        let row = words.collect::<Vec<_>>().join(" ");
        if row.trim().is_empty() {
            return false;
        }
        if !self.text.is_empty() {
            self.text.push_str(if self.has_gap { "\n\n" } else { "\n" });
        }
        if self.has_bullet {
            self.text.push_str("\u{2022} ");
        }
        self.text.push_str(&row);
        self.has_gap = false;
        self.has_bullet = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks the text of each HTML.
    #[track_caller]
    fn assert_texts(cases: &[(&str, &str)]) {
        for (html, expected) in cases {
            assert_eq!(plain_text(html), *expected, "{html:?}");
        }
    }

    #[test]
    fn fr_16_html_without_text_is_empty() {
        for html in [
            "",
            " ",
            " \r\n\t",
            "\n\n",
            "<p> </p>",
            "<p></p>\n<br>",
            "<!-- x -->",
        ] {
            assert_eq!(plain_text(html), "", "{html:?}");
        }
    }

    #[test]
    fn fr_11_tags_and_comments_are_left_out() {
        assert_texts(&[
            ("a <b>b</b><i>c</i>", "a bc"),
            (
                "<a href=\"https://a.example/?x=1&amp;y=2\">link</a>",
                "link",
            ),
            ("<a title=\"1 > 0\">link</a>", "link"),
            ("a<img src='x'/>b", "ab"),
            ("<!DOCTYPE html>a", "a"),
            ("a<!-- <p>x</p> > -->b", "ab"),
        ]);
    }

    #[test]
    fn fr_11_content_of_script_and_style_is_left_out() {
        assert_texts(&[
            ("a<script>if (1 < 2) \"<p>\"</script>b", "ab"),
            ("a<STYLE type=\"text/css\">p { }</STYLE>b", "ab"),
        ]);
    }

    #[test]
    fn fr_11_less_than_without_a_tag_is_text() {
        assert_texts(&[
            ("1 < 2", "1 < 2"),
            ("1 <2", "1 <2"),
            ("I <3 you", "I <3 you"),
            ("a <", "a <"),
            ("a > b", "a > b"),
        ]);
    }

    #[test]
    fn fr_12_br_starts_a_new_row() {
        assert_texts(&[
            ("a<br>b", "a\nb"),
            ("a<br/>b<BR />c", "a\nb\nc"),
            ("a<br><br>b", "a\n\nb"),
        ]);
    }

    #[test]
    fn fr_12_div_li_and_tr_start_a_row_only_when_needed() {
        assert_texts(&[
            ("<div>a</div><div>b</div>", "a\nb"),
            ("a<div>b</div>c", "a\nb\nc"),
            ("<div><div>a</div></div><div>b</div>", "a\nb"),
            ("a<br><div>b</div>", "a\nb"),
            (
                "<table><tr><td>a</td></tr><tr><td>b</td></tr></table>",
                "a\nb",
            ),
        ]);
    }

    #[test]
    fn fr_12_paragraphs_have_one_empty_row_between_them() {
        for tag in ["p", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "P"] {
            let html = format!("a<{tag} class=\"x\">b</{tag}><{tag}>c</{tag}>d");
            assert_eq!(plain_text(&html), "a\n\nb\n\nc\n\nd", "{tag}");
        }
        assert_texts(&[("<p>a</p><br><p>b</p>", "a\n\nb"), ("<p>a<p>b", "a\n\nb")]);
    }

    /// Only the whole name of a tag counts.
    #[test]
    fn fr_12_other_tags_start_no_row() {
        for tag in ["pre", "span", "track", "link", "divx", "brx"] {
            assert_eq!(plain_text(&format!("a<{tag}>b")), "ab", "{tag}");
        }
    }

    #[test]
    fn fr_13_list_items_have_a_bullet() {
        assert_texts(&[
            ("<ul><li>a</li><li>b</li></ul>", "• a\n• b"),
            ("<ol><li>a<li>b</ol>c", "• a\n• b\n\nc"),
            ("<li><div>a</div></li><li>b</li>", "• a\n• b"),
            ("<ul><li>a<ul><li>b</li></ul></li></ul>", "• a\n\n• b"),
        ]);
    }

    #[test]
    fn fr_13_block_directly_after_the_bullet_stays_on_its_row() {
        assert_texts(&[
            ("<li><p>a</p></li>", "• a"),
            ("<li><p>a</p><p>b</p></li>", "• a\n\nb"),
            // The line breaks are only spaces (FR-14, FR-16).
            ("<ul>\n<li>\n<p>a</p>\n</li>\n</ul>", "• a"),
        ]);
    }

    #[test]
    fn fr_14_line_breaks_are_rows_without_a_block_tag() {
        assert_texts(&[
            ("a\nb", "a\nb"),
            ("a\r\nb\r\n", "a\nb"),
            ("a\n\nb", "a\n\nb"),
            ("<b>a</b>\n<i>b</i>", "a\nb"),
            ("a\nb<!-- <p> -->", "a\nb"),
        ]);
    }

    #[test]
    fn fr_14_line_breaks_are_spaces_with_a_block_tag() {
        assert_texts(&[
            ("<p>a\nb</p>", "a b"),
            ("<p>a\r\nb</p>\r\n\r\n<p>c</p>\r\n", "a b\n\nc"),
            ("a\nb<BR>c", "a b\nc"),
        ]);
    }

    #[test]
    fn fr_15_character_references_become_characters() {
        assert_texts(&[
            ("a &amp; b", "a & b"),
            ("&eacute;&#8217;&#x2019;&quot;", "\u{e9}\u{2019}\u{2019}\""),
            ("&lt;p&gt;a&lt;/p&gt;", "<p>a</p>"),
        ]);
    }

    /// AC-8: the character of a reference never begins another one.
    #[test]
    fn fr_15_references_are_replaced_once() {
        assert_texts(&[("&amp;lt;", "&lt;"), ("&amp;eacute;", "&eacute;")]);
    }

    #[test]
    fn fr_16_no_break_spaces_are_spaces() {
        assert_texts(&[("a&nbsp;&nbsp;b", "a b"), ("<p>&nbsp;</p>", "")]);
    }

    #[test]
    fn fr_13_list_items_without_text_are_left_out() {
        assert_texts(&[
            (
                "<ul><li>a</li><li></li><li> </li><li>b</li></ul>",
                "• a\n• b",
            ),
            ("<li></li>", ""),
        ]);
    }

    #[test]
    fn fr_15_unknown_references_stay() {
        for text in [
            "&nope;",
            "AT&T",
            "a & b",
            "a &",
            "&;",
            "&#;",
            "&#x;",
            "&#0;",
            "&#xD800;",
            "&#x110000;",
        ] {
            assert_eq!(plain_text(text), text);
        }
    }

    #[test]
    fn fr_16_spaces_are_joined_and_trimmed() {
        assert_texts(&[
            ("  a   b  ", "a b"),
            ("a\t \tb", "a b"),
            ("a <b> b</b>", "a b"),
            ("a  \n  b", "a\nb"),
            ("<p> a </p> <p> b </p>", "a\n\nb"),
        ]);
    }

    #[test]
    fn fr_16_empty_rows_are_joined_and_trimmed() {
        assert_texts(&[
            ("\n\na\n\n \n\nb\n\n", "a\n\nb"),
            ("<br>a<br><br><br><br>b<br>", "a\n\nb"),
        ]);
    }

    #[test]
    fn fr_17_rows_are_in_the_form_in_which_they_are_shown() {
        assert_texts(&[
            ("a\x1bb", "a b"),
            ("a\u{202e}b", "a b"),
            (
                "\u{ff97}\u{ff7c}\u{ff9e}\u{ff75}",
                "\u{30e9}\u{30b8}\u{30aa}",
            ),
            ("e&#x301;", "\u{e9}"),
            ("a\u{ad}b", "ab"),
        ]);
    }

    #[test]
    fn fr_11_comment_ends_at_its_first_end() {
        assert_texts(&[("a<!-->b", "ab"), ("a<!-- x -->b-->c", "ab-->c")]);
    }

    /// A feed may be 20 MB large. This takes minutes when the time grows with the square.
    #[test]
    fn fr_11_repeated_broken_html_is_fast() {
        for part in [
            "<", "&", "&a", "<!--", "<a", "</", "<a b='", "<script>", "</script", "<li>", "<br>",
            "\n",
        ] {
            plain_text(&part.repeat(200_000));
            plain_text(&format!("<script>{}", part.repeat(200_000)));
        }
    }

    /// The spec does not say what is shown for these, but they must not end the thread.
    #[test]
    fn fr_11_broken_html_does_not_panic() {
        for html in [
            "a <b",
            "<",
            "</",
            "<!",
            "<!--",
            "<!-- a",
            "<script>a",
            "<a b='",
            "</p",
            "&#xD800;",
        ] {
            plain_text(html);
        }
    }
}
