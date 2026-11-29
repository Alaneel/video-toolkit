//! Command palette: ⌘K (Ctrl+K) searches every page, format, tool and action,
//! in the manner of Raycast, Linear and VS Code.
//!
//! Matching is fuzzy and word-order independent ("pdf merge" finds "Merge
//! PDFs"), favouring consecutive characters and word starts. With no query
//! the palette lists recent commands first, then everything by group. It is
//! generic over the action type: the window decides what a command does,
//! this module ranks, draws and handles the keyboard.
use crate::theme::{self, Icon};
use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align, Color32, FontId, Id, Key, Layout, Modifiers, Rect,
    RichText, Sense, Stroke, TextFormat,
};
use std::time::Instant;

pub struct Command<A> {
    /// Stable identity for the recent list, such as `page:convert`.
    pub key: String,
    pub title: String,
    /// More words that should find the command, such as "audio extract".
    pub keywords: String,
    /// A longer description, matched with the least weight.
    pub detail: String,
    pub group: &'static str,
    pub icon: Icon,
    pub hue: Color32,
    pub shortcut: Option<String>,
    pub action: A,
}

impl<A> Command<A> {
    pub fn new(
        key: impl Into<String>,
        title: impl Into<String>,
        group: &'static str,
        icon: Icon,
        action: A,
    ) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            keywords: String::new(),
            detail: String::new(),
            group,
            icon,
            hue: theme::muted(),
            shortcut: None,
            action,
        }
    }

    pub fn keywords(mut self, keywords: impl Into<String>) -> Self {
        self.keywords = keywords.into();
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn hue(mut self, hue: Color32) -> Self {
        self.hue = hue;
        self
    }

    pub fn shortcut(mut self, shortcut: Option<String>) -> Self {
        self.shortcut = shortcut;
        self
    }
}

const MAX_RECENT: usize = 5;
const ROW_HEIGHT: f32 = 40.0;
const HEADING_HEIGHT: f32 = 30.0;
const SEARCH_HEIGHT: f32 = 54.0;
const FOOTER_HEIGHT: f32 = 38.0;
const VISIBLE_ROWS: f32 = 8.5;

#[derive(Default)]
pub struct Palette {
    open: bool,
    query: String,
    selected: usize,
    recent: Vec<String>,
    opened_at: Option<Instant>,
    /// Scroll the selection into view after a keyboard move.
    follow: bool,
    /// Whether the recent list is saved for future launches.
    persist: bool,
}

/// A command matched by the current query.
#[derive(Debug, PartialEq)]
struct Hit {
    index: usize,
    /// Character positions in the title to highlight.
    marks: Vec<usize>,
}

#[derive(Debug, PartialEq)]
enum Line {
    Heading(&'static str),
    Hit(Hit),
}

impl Palette {
    /// A palette that remembers recent commands between launches. Capture
    /// runs start from `VTK_RECENT` instead and never write.
    pub fn load() -> Self {
        let capturing = std::env::var_os("VTK_SCREENSHOT").is_some();
        let recent = if capturing {
            std::env::var("VTK_RECENT")
                .map(|keys| keys.split(',').map(str::to_owned).collect())
                .unwrap_or_default()
        } else {
            recent_path()
                .and_then(|path| std::fs::read_to_string(path).ok())
                .and_then(|json| serde_json::from_str::<Vec<String>>(&json).ok())
                .unwrap_or_default()
        };
        Self {
            recent,
            persist: !capturing,
            ..Self::default()
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self, query: &str) {
        self.open = true;
        self.query = query.to_owned();
        self.selected = 0;
        self.opened_at = Some(Instant::now());
        self.follow = true;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open("");
        }
    }

    /// Draw the palette while open; returns the action the user picked.
    pub fn show<A: Clone>(&mut self, ctx: &egui::Context, commands: &[Command<A>]) -> Option<A> {
        if !self.open {
            return None;
        }
        let lines = rank(&self.query, commands, &self.recent);
        let hits: Vec<usize> = lines
            .iter()
            .filter_map(|line| match line {
                Line::Hit(hit) => Some(hit.index),
                Line::Heading(_) => None,
            })
            .collect();
        self.selected = self.selected.min(hits.len().saturating_sub(1));

        // Keys are taken before the text field draws, so it never sees them.
        let (down, up, enter, escape) = ctx.input_mut(|input| {
            let up = input.consume_key(Modifiers::NONE, Key::ArrowUp)
                | input.consume_key(Modifiers::SHIFT, Key::Tab);
            let down = input.consume_key(Modifiers::NONE, Key::ArrowDown)
                | input.consume_key(Modifiers::NONE, Key::Tab);
            let enter = input.consume_key(Modifiers::NONE, Key::Enter);
            let escape = input.consume_key(Modifiers::NONE, Key::Escape);
            (down, up, enter, escape)
        });
        if escape {
            self.close();
            return None;
        }
        if !hits.is_empty() {
            if down {
                self.selected = (self.selected + 1) % hits.len();
                self.follow = true;
            }
            if up {
                self.selected = (self.selected + hits.len() - 1) % hits.len();
                self.follow = true;
            }
        }
        let mut chosen = enter.then(|| hits.get(self.selected).copied()).flatten();

        let screen = ctx.screen_rect();
        let appear = self
            .opened_at
            .map(|at| (at.elapsed().as_secs_f32() / 0.14).min(1.0))
            .unwrap_or(1.0);
        if appear < 1.0 {
            ctx.request_repaint();
        }
        let content: f32 = lines
            .iter()
            .map(|line| match line {
                Line::Heading(_) => HEADING_HEIGHT,
                Line::Hit(_) => ROW_HEIGHT,
            })
            .sum::<f32>()
            + 12.0;
        let list_height = if hits.is_empty() {
            104.0
        } else {
            content.min(ROW_HEIGHT * VISIBLE_ROWS + 12.0)
        };
        let width = (screen.width() - 48.0).min(620.0);
        let height = SEARCH_HEIGHT + 1.0 + list_height + 1.0 + FOOTER_HEIGHT;
        let top = screen.top() + (screen.height() * 0.13).clamp(40.0, 132.0);
        let card = Rect::from_min_size(
            pos2(
                screen.center().x - width / 2.0,
                top - (1.0 - ease_out(appear)) * 8.0,
            ),
            vec2(width, height),
        );
        let mut close = false;

        egui::Area::new(Id::new("command_palette"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                // Cover the window so nothing underneath reacts to the pointer.
                ui.allocate_rect(screen, Sense::hover());
                let dim = if theme::is_dark() { 150.0 } else { 70.0 };
                ui.painter().rect_filled(
                    screen,
                    0.0,
                    Color32::from_black_alpha((dim * ease_out(appear)) as u8),
                );
                ui.painter().add(
                    egui::epaint::Shadow {
                        extrusion: 28.0,
                        color: Color32::from_black_alpha(theme::palette().shadow.saturating_mul(2)),
                    }
                    .tessellate(card.translate(vec2(0.0, 8.0)), 14.0),
                );
                ui.painter().rect(
                    card,
                    14.0,
                    theme::surface(),
                    Stroke::new(1.0_f32, theme::line_strong()),
                );

                // Search field.
                let search = Rect::from_min_size(card.min, vec2(width, SEARCH_HEIGHT));
                theme::paint_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        pos2(search.left() + 26.0, search.center().y),
                        vec2(17.0, 17.0),
                    ),
                    Icon::Search,
                    theme::muted(),
                );
                let field = Rect::from_min_max(
                    pos2(search.left() + 46.0, search.center().y - 12.0),
                    pos2(search.right() - 64.0, search.center().y + 12.0),
                );
                let before = self.query.clone();
                let response = ui.put(
                    field,
                    egui::TextEdit::singleline(&mut self.query)
                        .id(Id::new("command_palette_query"))
                        .frame(false)
                        .lock_focus(true)
                        .margin(vec2(0.0, 2.0))
                        .desired_width(field.width())
                        .font(FontId::proportional(16.0))
                        .text_color(theme::text())
                        .hint_text(
                            RichText::new("Search pages, formats, tools and actions")
                                .color(theme::faint()),
                        ),
                );
                response.request_focus();
                if self.query != before {
                    self.selected = 0;
                    self.follow = true;
                }
                let mut esc = ui.child_ui(
                    Rect::from_min_max(
                        pos2(search.right() - 60.0, search.top()),
                        pos2(search.right() - 16.0, search.bottom()),
                    ),
                    Layout::right_to_left(Align::Center),
                );
                theme::kbd(&mut esc, "esc");
                divider(ui, search.bottom(), card);

                // Results.
                let list = Rect::from_min_size(
                    pos2(card.left(), search.bottom() + 1.0),
                    vec2(width, list_height),
                );
                let mut list_ui = ui.child_ui(list, Layout::top_down(Align::Min));
                list_ui.set_clip_rect(list.intersect(ui.clip_rect()));
                if hits.is_empty() {
                    no_results(&mut list_ui, list, &self.query);
                } else {
                    let follow = std::mem::take(&mut self.follow);
                    let moved = ctx.input(|input| input.pointer.is_moving());
                    egui::ScrollArea::vertical()
                        .id_source("command_palette_results")
                        .max_height(list_height)
                        .auto_shrink([false, false])
                        .show(&mut list_ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.add_space(6.0);
                            let mut row = 0;
                            for line in &lines {
                                match line {
                                    Line::Heading(title) => heading(ui, title),
                                    Line::Hit(hit) => {
                                        let selected = row == self.selected;
                                        let response = result_row(
                                            ui,
                                            &commands[hit.index],
                                            &hit.marks,
                                            selected,
                                            !self.query.trim().is_empty(),
                                        );
                                        if selected && follow {
                                            response.scroll_to_me(None);
                                        }
                                        if response.hovered() && moved {
                                            self.selected = row;
                                        }
                                        if response.clicked() {
                                            chosen = Some(hit.index);
                                        }
                                        row += 1;
                                    }
                                }
                            }
                            ui.add_space(6.0);
                        });
                }
                divider(ui, list.bottom(), card);
                footer(
                    ui,
                    Rect::from_min_max(pos2(card.left(), list.bottom() + 1.0), card.max),
                    (!self.query.trim().is_empty()).then_some(hits.len()),
                );

                let pressed_outside = ctx.input(|input| {
                    input.pointer.any_pressed()
                        && input
                            .pointer
                            .interact_pos()
                            .is_some_and(|pointer| !card.contains(pointer))
                });
                close |= pressed_outside;
            });

        if let Some(index) = chosen {
            let command = &commands[index];
            self.remember(&command.key);
            self.close();
            return Some(command.action.clone());
        }
        if close {
            self.close();
        }
        None
    }

    fn remember(&mut self, key: &str) {
        self.recent.retain(|recent| recent != key);
        self.recent.insert(0, key.to_owned());
        self.recent.truncate(MAX_RECENT);
        if self.persist {
            if let Some(path) = recent_path() {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(path, serde_json::json!(self.recent).to_string());
            }
        }
    }
}

fn recent_path() -> Option<std::path::PathBuf> {
    crate::os::config_file("recent-commands.json")
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// The lines to show: grouped with recent first for an empty query, or one
/// list ranked by match quality.
fn rank<A>(query: &str, commands: &[Command<A>], recent: &[String]) -> Vec<Line> {
    let index_of = |key: &str| commands.iter().position(|command| command.key == key);
    if query.trim().is_empty() {
        let recent: Vec<usize> = recent.iter().filter_map(|key| index_of(key)).collect();
        let mut lines = Vec::new();
        if !recent.is_empty() {
            lines.push(Line::Heading("Recent"));
            lines.extend(recent.iter().map(|&index| {
                Line::Hit(Hit {
                    index,
                    marks: Vec::new(),
                })
            }));
        }
        let mut groups: Vec<&'static str> = Vec::new();
        for command in commands {
            if !groups.contains(&command.group) {
                groups.push(command.group);
            }
        }
        for group in groups {
            lines.push(Line::Heading(group));
            for (index, command) in commands.iter().enumerate() {
                if command.group == group && !recent.contains(&index) {
                    lines.push(Line::Hit(Hit {
                        index,
                        marks: Vec::new(),
                    }));
                }
            }
        }
        // A group whose commands all moved to Recent keeps no heading.
        let mut kept = Vec::with_capacity(lines.len());
        for (position, line) in lines.iter().enumerate() {
            let empty_heading = matches!(line, Line::Heading(_))
                && !matches!(lines.get(position + 1), Some(Line::Hit(_)));
            if !empty_heading {
                kept.push(position);
            }
        }
        return lines
            .into_iter()
            .enumerate()
            .filter(|(position, _)| kept.contains(position))
            .map(|(_, line)| line)
            .collect();
    }
    let mut scored: Vec<(i32, Hit)> = commands
        .iter()
        .enumerate()
        .filter_map(|(index, command)| {
            let (mut score, marks) = score_command(query, command)?;
            if recent.contains(&command.key) {
                score += 4;
            }
            Some((score, Hit { index, marks }))
        })
        .collect();
    scored.sort_by(|(a_score, a), (b_score, b)| {
        b_score
            .cmp(a_score)
            .then(
                commands[a.index]
                    .title
                    .len()
                    .cmp(&commands[b.index].title.len()),
            )
            .then(a.index.cmp(&b.index))
    });
    scored.into_iter().map(|(_, hit)| Line::Hit(hit)).collect()
}

/// Every query word must match the title (fuzzily) or, for less, appear in
/// the keywords or group name, or for least in the detail. Those match as
/// substrings: scattered letters across a long description would match
/// almost any query.
fn score_command<A>(query: &str, command: &Command<A>) -> Option<(i32, Vec<usize>)> {
    let extra = format!("{} {}", command.keywords, command.group).to_lowercase();
    let detail = command.detail.to_lowercase();
    let mut total = 0;
    let mut marks = Vec::new();
    for word in query.split_whitespace() {
        let word_lower = word.to_lowercase();
        let in_title = fuzzy(word, &command.title);
        let in_keywords = keyword_score(&word_lower, &extra)
            .or_else(|| keyword_score(&word_lower, &detail).map(|score| score * 2 / 3));
        match (in_title, in_keywords) {
            (Some((title, positions)), keywords) if keywords.is_none_or(|k| title >= k) => {
                total += title;
                marks.extend(positions);
            }
            (_, Some(keywords)) => total += keywords,
            _ => return None,
        }
    }
    marks.sort_unstable();
    marks.dedup();
    Some((total, marks))
}

/// Substring match in lower-case `keywords`; a match at a word start counts
/// for more.
fn keyword_score(word: &str, keywords: &str) -> Option<i32> {
    let at = keywords.find(word)?;
    let word_start = keywords[..at]
        .chars()
        .next_back()
        .is_none_or(|previous| !previous.is_alphanumeric());
    Some(if word_start { 12 } else { 6 })
}

/// Fuzzy subsequence match of `query` in `text`, ignoring case. Consecutive
/// characters, word starts and an early first match score higher. Returns
/// the score and the matched character positions.
pub fn fuzzy(query: &str, text: &str) -> Option<(i32, Vec<usize>)> {
    let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return Some((0, Vec::new()));
    }
    let original: Vec<char> = text.chars().collect();
    let lower: Vec<char> = original
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let mut best: Option<(i32, Vec<usize>)> = None;
    // Greedy from every possible first character, keeping the best run.
    for start in (0..lower.len()).filter(|&i| lower[i] == needle[0]) {
        let mut positions = vec![start];
        let mut next = start + 1;
        for &wanted in &needle[1..] {
            match (next..lower.len()).find(|&i| lower[i] == wanted) {
                Some(found) => {
                    positions.push(found);
                    next = found + 1;
                }
                None => break,
            }
        }
        if positions.len() < needle.len() {
            // Later starts only have fewer characters left to match.
            break;
        }
        let score = score_positions(&original, &positions);
        if best.as_ref().is_none_or(|(top, _)| score > *top) {
            best = Some((score, positions));
        }
    }
    best
}

fn score_positions(text: &[char], positions: &[usize]) -> i32 {
    let word_start = |i: usize| {
        i == 0
            || !text[i - 1].is_alphanumeric()
            || (text[i].is_uppercase() && text[i - 1].is_lowercase())
    };
    let mut score = 0;
    for (n, &i) in positions.iter().enumerate() {
        score += 1;
        if word_start(i) {
            score += 8;
        }
        if n > 0 {
            let gap = i - positions[n - 1] - 1;
            if gap == 0 {
                // Runs beat scattered initials: "pdf" prefers "Split PDF"
                // over "Pick a dark file".
                score += 10;
            } else {
                score -= gap.min(6) as i32;
            }
        }
    }
    if positions[0] == 0 {
        score += 6;
    }
    score - positions[0].min(12) as i32 / 3
}

fn divider(ui: &egui::Ui, y: f32, card: Rect) {
    ui.painter()
        .hline(card.x_range(), y + 0.5, Stroke::new(1.0_f32, theme::line()));
}

fn heading(ui: &mut egui::Ui, title: &str) {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), HEADING_HEIGHT), Sense::hover());
    ui.painter().text(
        pos2(rect.left() + 20.0, rect.bottom() - 8.0),
        egui::Align2::LEFT_BOTTOM,
        title.to_uppercase(),
        theme::semibold(10.5),
        theme::faint(),
    );
}

fn result_row<A>(
    ui: &mut egui::Ui,
    command: &Command<A>,
    marks: &[usize],
    selected: bool,
    show_group: bool,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    let pill = rect.shrink2(vec2(8.0, 2.0));
    let painter = ui.painter();
    if selected {
        painter.rect_filled(pill, 8.0, theme::hover());
    }
    let tile = Rect::from_center_size(pos2(pill.left() + 22.0, pill.center().y), vec2(26.0, 26.0));
    theme::paint_icon_tile(painter, tile, command.icon, command.hue);

    let mut right = pill.right() - 12.0;
    if let Some(shortcut) = &command.shortcut {
        let size = theme::key_cap_size(painter, shortcut);
        let key = Rect::from_min_size(pos2(right - size.x, pill.center().y - size.y / 2.0), size);
        theme::paint_key_cap(painter, key, shortcut);
        right = key.left() - 10.0;
    }
    if show_group || selected {
        let label = if selected && !show_group {
            "Open"
        } else {
            command.group
        };
        let galley =
            painter.layout_no_wrap(label.to_owned(), FontId::proportional(12.0), theme::faint());
        painter.galley(
            pos2(
                right - galley.size().x,
                pill.center().y - galley.size().y / 2.0,
            ),
            galley.clone(),
        );
        right -= galley.size().x + 10.0;
    }

    let mut job = LayoutJob::default();
    let plain = TextFormat {
        font_id: FontId::proportional(14.0),
        color: theme::text(),
        ..Default::default()
    };
    let marked = TextFormat {
        font_id: theme::semibold(14.0),
        color: theme::accent(),
        ..Default::default()
    };
    for (position, character) in command.title.chars().enumerate() {
        let format = if marks.contains(&position) {
            &marked
        } else {
            &plain
        };
        job.append(character.encode_utf8(&mut [0; 4]), 0.0, format.clone());
    }
    job.wrap.max_width = (right - tile.right() - 12.0).max(40.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    ui.painter().galley(
        pos2(tile.right() + 12.0, pill.center().y - galley.size().y / 2.0),
        galley,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn no_results(ui: &mut egui::Ui, area: Rect, query: &str) {
    ui.painter().text(
        pos2(area.center().x, area.top() + 40.0),
        egui::Align2::CENTER_CENTER,
        format!("No results for “{}”", query.trim()),
        theme::semibold(14.0),
        theme::text(),
    );
    ui.painter().text(
        pos2(area.center().x, area.top() + 64.0),
        egui::Align2::CENTER_CENTER,
        "Try a page, a format such as MP3, or a tool such as Merge PDFs.",
        FontId::proportional(12.5),
        theme::muted(),
    );
}

/// Key hints, and the result count while searching.
fn footer(ui: &mut egui::Ui, area: Rect, results: Option<usize>) {
    let mut bar = ui.child_ui(
        area.shrink2(vec2(18.0, 0.0)),
        Layout::left_to_right(Align::Center),
    );
    bar.spacing_mut().item_spacing.x = 4.0;
    let hint = |ui: &mut egui::Ui, keys: &[&str], text: &str| {
        for key in keys {
            theme::kbd(ui, key);
        }
        ui.add_space(2.0);
        ui.label(RichText::new(text).size(12.0).color(theme::muted()));
        ui.add_space(12.0);
    };
    hint(&mut bar, &["\u{2191}", "\u{2193}"], "Navigate");
    hint(&mut bar, &["\u{21B5}"], "Open");
    if let Some(results) = results {
        bar.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let text = if results == 1 {
                "1 result".to_string()
            } else {
                format!("{results} results")
            };
            ui.label(RichText::new(text).size(12.0).color(theme::faint()));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands() -> Vec<Command<u8>> {
        vec![
            Command::new("page:convert", "Convert", "Pages", Icon::Home, 0),
            Command::new("tool:pdf-merge", "Merge PDFs", "File tools", Icon::Pdf, 1)
                .keywords("combine join"),
            Command::new("format:mp3", "Convert to MP3", "Convert to", Icon::Audio, 2)
                .keywords("audio sound extract"),
            Command::new("page:settings", "Settings", "Pages", Icon::Settings, 3)
                .keywords("preferences appearance"),
            Command::new("tool:pdf-split", "Split PDF", "File tools", Icon::Pdf, 4),
        ]
    }

    fn titles(lines: &[Line], commands: &[Command<u8>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| match line {
                Line::Heading(title) => format!("# {title}"),
                Line::Hit(hit) => commands[hit.index].title.clone(),
            })
            .collect()
    }

    #[test]
    fn fuzzy_prefers_consecutive_word_start_matches() {
        let (tight, marks) = fuzzy("pdf", "Split PDF").unwrap();
        assert_eq!(marks, [6, 7, 8], "the PDF word, not the p in Split");
        let (loose, _) = fuzzy("pdf", "Pick a dark file").unwrap();
        assert!(tight > loose);
        assert!(fuzzy("xyz", "Convert").is_none());
        assert!(fuzzy("MP3", "Convert to mp3").is_some(), "case-insensitive");
    }

    #[test]
    fn words_match_in_any_order_and_keywords_count_for_less() {
        let commands = commands();
        let lines = rank("pdf merge", &commands, &[]);
        assert_eq!(titles(&lines, &commands)[0], "Merge PDFs");
        let lines = rank("audio", &commands, &[]);
        assert_eq!(titles(&lines, &commands), ["Convert to MP3"]);
        let lines = rank("preferences", &commands, &[]);
        assert_eq!(titles(&lines, &commands), ["Settings"]);
    }

    #[test]
    fn keywords_outrank_words_in_a_description() {
        let commands = commands();
        let lines = rank("audio", &commands, &[]);
        assert_eq!(titles(&lines, &commands), ["Convert to MP3"]);
        let commands = vec![
            Command::new("a", "PDF to text", "File tools", Icon::Pdf, 0)
                .detail("Scanned images need OCR"),
            Command::new("b", "Convert to PNG", "Convert to", Icon::Image, 1)
                .keywords("image photo"),
        ];
        let lines = rank("image", &commands, &[]);
        assert_eq!(titles(&lines, &commands), ["Convert to PNG", "PDF to text"]);
    }

    #[test]
    fn keywords_need_the_whole_word_not_scattered_letters() {
        assert_eq!(keyword_score("join", "combine join"), Some(12));
        assert_eq!(keyword_score("oin", "combine join"), Some(6));
        assert_eq!(keyword_score("cbj", "combine join"), None);
        let commands = commands();
        assert!(rank("cbn", &commands, &[]).is_empty());
    }

    #[test]
    fn empty_query_lists_recent_first_then_groups_without_duplicates() {
        let commands = commands();
        let recent = vec!["page:settings".to_string(), "missing:command".to_string()];
        let lines = rank("", &commands, &recent);
        assert_eq!(
            titles(&lines, &commands),
            [
                "# Recent",
                "Settings",
                "# Pages",
                "Convert",
                "# File tools",
                "Merge PDFs",
                "Split PDF",
                "# Convert to",
                "Convert to MP3",
            ]
        );
    }

    #[test]
    fn a_group_emptied_by_recent_loses_its_heading() {
        let commands = vec![
            Command::new("a", "Alpha", "First", Icon::Home, 0),
            Command::new("b", "Beta", "Second", Icon::Home, 1),
        ];
        let lines = rank("", &commands, &["a".to_string()]);
        assert_eq!(
            titles(&lines, &commands),
            ["# Recent", "Alpha", "# Second", "Beta"]
        );
    }

    #[test]
    fn recent_commands_win_ties() {
        let commands = vec![
            Command::new("a", "Split video", "Editors", Icon::Grid, 0),
            Command::new("b", "Split audio", "Editors", Icon::Grid, 1),
        ];
        let lines = rank("split", &commands, &["b".to_string()]);
        assert_eq!(titles(&lines, &commands)[0], "Split audio");
    }

    #[test]
    fn remembering_moves_a_command_to_the_front_and_caps_the_list() {
        let mut palette = Palette::default();
        for key in ["a", "b", "c", "d", "e", "f", "b"] {
            palette.remember(key);
        }
        assert_eq!(palette.recent, ["b", "f", "e", "d", "c"]);
    }

    #[test]
    fn keyboard_picks_the_selected_command_and_closes() {
        let ctx = egui::Context::default();
        theme::configure(&ctx, None);
        let mut palette = Palette::default();
        palette.open("pdf");
        let commands = commands();
        let press = |key| egui::Event::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let mut picked = None;
        for events in [vec![], vec![press(Key::ArrowDown)], vec![press(Key::Enter)]] {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                if let Some(action) = palette.show(ctx, &commands) {
                    picked = Some(action);
                }
            });
        }
        // "pdf": Split PDF ranks above Merge PDFs (shorter title on a tie or
        // a tighter match); one step down picks the second result.
        let lines = rank("pdf", &commands, &[]);
        let Line::Hit(second) = &lines[1] else {
            panic!("expected results");
        };
        assert_eq!(picked, Some(commands[second.index].action));
        assert!(!palette.is_open());
    }

    #[test]
    fn escape_closes_without_choosing() {
        let ctx = egui::Context::default();
        theme::configure(&ctx, None);
        let mut palette = Palette::default();
        palette.open("");
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Escape,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut picked = None;
        let _ = ctx.run(input, |ctx| picked = palette.show(ctx, &commands()));
        assert_eq!(picked, None);
        assert!(!palette.is_open());
    }
}
