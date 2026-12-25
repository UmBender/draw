//! Export menu of the tablet interface: what is exported, in which format and
//! where it goes, without GPU or platform calls (T244).

use draw_sys::android::storage::{FileOutcome, FileTarget, SafMimeType, clean_file_name};

use crate::shell::message::{Message, MessageAction};

/// What part of the drawing is exported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportWhat {
    /// The current page.
    #[default]
    Page,
    /// What is on the screen.
    Screen,
    /// The selected shapes.
    Selection,
}

/// The format of the exported file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportFormat {
    /// PNG image.
    #[default]
    Png,
    /// SVG vector drawing.
    Svg,
    /// Native `.draw` document.
    Draw,
}

impl ExportFormat {
    /// The file extension, without the dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
            Self::Draw => "draw",
        }
    }

    /// The type given to the platform.
    #[must_use]
    pub const fn mime(self) -> SafMimeType {
        match self {
            Self::Png => SafMimeType::PngImage,
            Self::Svg => SafMimeType::SvgImage,
            Self::Draw => SafMimeType::DrawDocument,
        }
    }
}

/// Where the exported file goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportDestination {
    /// The picture gallery.
    Gallery,
    /// A folder the person chooses.
    Folder,
    /// The share screen.
    Share,
    /// The clipboard, as an image (T261).
    Clipboard,
}

impl ExportDestination {
    /// The platform target of this destination.
    #[must_use]
    pub const fn target(self) -> FileTarget {
        match self {
            Self::Gallery => FileTarget::Gallery,
            Self::Folder => FileTarget::Folder,
            Self::Share => FileTarget::Share,
            Self::Clipboard => FileTarget::Clipboard,
        }
    }
}

/// One control of the export panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportControl {
    /// Choose what is exported.
    What(ExportWhat),
    /// Choose the format.
    Format(ExportFormat),
    /// Switch the transparent background.
    Transparent,
    /// Export to a destination.
    To(ExportDestination),
}

/// The choices of the export panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExportMenu {
    /// What is exported.
    pub what: ExportWhat,
    /// The format.
    pub format: ExportFormat,
    /// Whether a PNG has a transparent background.
    pub transparent: bool,
}

impl ExportMenu {
    /// The menu as the panel opens: `what` is Page, the rest is kept.
    #[must_use]
    pub const fn opened(self) -> Self {
        Self {
            what: ExportWhat::Page,
            ..self
        }
    }

    /// `what` as it can be now: Page for SVG and .draw, and for a selection
    /// that is gone.
    #[must_use]
    pub fn what_now(self, has_selection: bool) -> ExportWhat {
        if self.is_enabled(ExportControl::What(self.what), has_selection) {
            self.what
        } else {
            ExportWhat::Page
        }
    }

    /// Page, Screen, Selection for PNG; Page for SVG; empty for .draw.
    #[must_use]
    pub fn whats(self) -> &'static [ExportWhat] {
        match self.format {
            ExportFormat::Png => &[ExportWhat::Page, ExportWhat::Screen, ExportWhat::Selection],
            ExportFormat::Svg => &[ExportWhat::Page],
            ExportFormat::Draw => &[],
        }
    }

    /// Whether `control` can be tapped.
    #[must_use]
    pub fn is_enabled(self, control: ExportControl, has_selection: bool) -> bool {
        match control {
            ExportControl::What(what) => {
                self.whats().contains(&what) && (what != ExportWhat::Selection || has_selection)
            }
            ExportControl::Format(_) => true,
            ExportControl::Transparent => {
                self.format == ExportFormat::Png
                    && self.what_now(has_selection) != ExportWhat::Screen
            }
            ExportControl::To(to) => {
                let png_only = matches!(
                    to,
                    ExportDestination::Gallery | ExportDestination::Clipboard
                );
                !png_only || self.format == ExportFormat::Png
            }
        }
    }

    /// Whether `control` is drawn highlighted.
    #[must_use]
    pub fn is_active(self, control: ExportControl, has_selection: bool) -> bool {
        match control {
            ExportControl::What(what) => what == self.what_now(has_selection),
            ExportControl::Format(format) => format == self.format,
            ExportControl::Transparent => {
                self.transparent && self.is_enabled(control, has_selection)
            }
            ExportControl::To(to) => to == self.main_destination(),
        }
    }

    /// Gallery for PNG, else Folder: drawn as the main button.
    #[must_use]
    pub const fn main_destination(self) -> ExportDestination {
        match self.format {
            ExportFormat::Png => ExportDestination::Gallery,
            ExportFormat::Svg | ExportFormat::Draw => ExportDestination::Folder,
        }
    }

    /// The menu after a tap; unchanged when the control is disabled or a
    /// destination.
    #[must_use]
    pub fn chosen(self, control: ExportControl, has_selection: bool) -> Self {
        if !self.is_enabled(control, has_selection) {
            return self;
        }
        match control {
            ExportControl::What(what) => Self { what, ..self },
            ExportControl::Format(format) => Self { format, ..self },
            ExportControl::Transparent => Self {
                transparent: !self.transparent,
                ..self
            },
            ExportControl::To(_) => self,
        }
    }

    /// What a destination asks for; `None` when it is disabled.
    #[must_use]
    pub fn request(
        self,
        to: ExportDestination,
        page: usize,
        has_selection: bool,
    ) -> Option<ExportRequest> {
        self.is_enabled(ExportControl::To(to), has_selection)
            .then(|| ExportRequest {
                what: self.what_now(has_selection),
                format: self.format,
                transparent: self.is_active(ExportControl::Transparent, has_selection),
                to,
                page,
            })
    }
}

/// One export to do. `what` and `transparent` are already as they can be:
/// `transparent` is false unless the format is PNG and `what` is not Screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportRequest {
    /// What is exported.
    pub what: ExportWhat,
    /// The format.
    pub format: ExportFormat,
    /// Whether the background is transparent.
    pub transparent: bool,
    /// Where it goes.
    pub to: ExportDestination,
    /// The page, from 0.
    pub page: usize,
}

/// The file name of `request` for the drawing named `drawing` (no extension),
/// cleaned with `clean_file_name`.
#[must_use]
pub fn file_name(drawing: &str, request: ExportRequest) -> String {
    let extension = request.format.extension();
    let page = request.page + 1;
    let name = match (request.format, request.what) {
        (ExportFormat::Draw, _) => format!("{drawing}.{extension}"),
        (_, ExportWhat::Selection) => format!("{drawing}-p{page}-selection.{extension}"),
        (_, ExportWhat::Page | ExportWhat::Screen) => format!("{drawing}-p{page}.{extension}"),
    };
    clean_file_name(&name)
}

/// What to say when the export of `name` ends with `outcome`; `None` says
/// nothing.
#[must_use]
pub fn result_message(
    request: ExportRequest,
    name: &str,
    outcome: &FileOutcome,
) -> Option<Message> {
    let copies = request.to == ExportDestination::Clipboard;
    match outcome {
        FileOutcome::Done { .. } if copies => Some(Message::done("Image copied")),
        FileOutcome::Done { place } => {
            Some(Message::done(if request.to == ExportDestination::Share {
                format!("Sent to the share screen: {name}")
            } else if place.contains('/') {
                format!("Saved to {place}: {name}")
            } else if place.is_empty() {
                format!("Saved: {name}")
            } else {
                format!("Saved: {place}")
            }))
        }
        FileOutcome::Cancelled => None,
        FileOutcome::Failed { reason } => {
            let reason = if reason.contains("(os error 28)") {
                "the storage is full"
            } else {
                reason
            };
            let what = if copies {
                "Could not copy the image"
            } else {
                "Could not export"
            };
            Some(
                Message::failed(format!("{what}: {reason}"))
                    .with_action(MessageAction::ExportAgain(request)),
            )
        }
    }
}

/// The text of `control`, short when `narrow`.
#[must_use]
pub const fn control_label(control: ExportControl, narrow: bool) -> &'static str {
    match control {
        ExportControl::What(ExportWhat::Page) => "This page",
        ExportControl::What(ExportWhat::Screen) => "On screen",
        ExportControl::What(ExportWhat::Selection) => "Selection",
        ExportControl::Format(ExportFormat::Png) if narrow => "PNG",
        ExportControl::Format(ExportFormat::Png) => "PNG image",
        ExportControl::Format(ExportFormat::Svg) if narrow => "SVG",
        ExportControl::Format(ExportFormat::Svg) => "SVG vector",
        ExportControl::Format(ExportFormat::Draw) if narrow => ".draw",
        ExportControl::Format(ExportFormat::Draw) => ".draw file",
        ExportControl::Transparent => "Transparent background",
        ExportControl::To(ExportDestination::Gallery) if narrow => "Gallery",
        ExportControl::To(ExportDestination::Gallery) => "Save to gallery",
        ExportControl::To(ExportDestination::Folder) if narrow => "Folder…",
        ExportControl::To(ExportDestination::Folder) => "Save to folder…",
        ExportControl::To(ExportDestination::Share) => "Share…",
        ExportControl::To(ExportDestination::Clipboard) => "Copy image",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use draw_sys::android::storage::{FileOutcome, FileTarget, SafMimeType};

    use crate::shell::message::{Message, MessageAction};

    const FORMATS: [ExportFormat; 3] = [ExportFormat::Png, ExportFormat::Svg, ExportFormat::Draw];
    const WHATS: [ExportWhat; 3] = [ExportWhat::Page, ExportWhat::Screen, ExportWhat::Selection];
    const DESTINATIONS: [ExportDestination; 3] = [
        ExportDestination::Gallery,
        ExportDestination::Folder,
        ExportDestination::Share,
    ];

    fn menu(what: ExportWhat, format: ExportFormat, transparent: bool) -> ExportMenu {
        ExportMenu {
            what,
            format,
            transparent,
        }
    }

    /// A request for page 2, as a menu would make it.
    fn request(what: ExportWhat, format: ExportFormat, to: ExportDestination) -> ExportRequest {
        ExportRequest {
            what,
            format,
            transparent: false,
            to,
            page: 1,
        }
    }

    // ---- AC-2 what -----------------------------------------------------------

    #[test]
    fn choices_follow_the_state() {
        // The choices of each format.
        for (format, whats) in [
            (ExportFormat::Png, &WHATS[..]),
            (ExportFormat::Svg, &[ExportWhat::Page][..]),
            (ExportFormat::Draw, &[][..]),
        ] {
            for stored in WHATS {
                let menu = menu(stored, format, false);
                assert_eq!(menu.whats(), whats, "{menu:?}");
                for has_selection in [false, true] {
                    // Enabled: offered, and a selection only when there is one.
                    for what in WHATS {
                        let enabled = whats.contains(&what)
                            && (what != ExportWhat::Selection || has_selection);
                        assert_eq!(
                            menu.is_enabled(ExportControl::What(what), has_selection),
                            enabled,
                            "{menu:?} {what:?} {has_selection}"
                        );
                    }
                    // What it can be now: the stored one if enabled, else the page.
                    let now = if menu.is_enabled(ExportControl::What(stored), has_selection) {
                        stored
                    } else {
                        ExportWhat::Page
                    };
                    assert_eq!(menu.what_now(has_selection), now, "{menu:?}");
                    for what in WHATS {
                        assert_eq!(
                            menu.is_active(ExportControl::What(what), has_selection),
                            what == now,
                            "{menu:?} {what:?} {has_selection}"
                        );
                    }
                }
            }
        }

        // A tap changes the choice; a tap on a disabled one changes nothing.
        let start = ExportMenu::default();
        let selection = ExportControl::What(ExportWhat::Selection);
        let screen = ExportControl::What(ExportWhat::Screen);
        assert_eq!(start.chosen(screen, false).what, ExportWhat::Screen);
        assert_eq!(start.chosen(selection, true).what, ExportWhat::Selection);
        assert_eq!(start.chosen(selection, false), start);
        let svg = menu(ExportWhat::Page, ExportFormat::Svg, false);
        assert_eq!(svg.chosen(screen, true), svg);
    }

    #[test]
    fn opening_starts_with_this_page() {
        assert_eq!(
            ExportMenu::default(),
            menu(ExportWhat::Page, ExportFormat::Png, false)
        );
        for what in WHATS {
            for format in FORMATS {
                for transparent in [false, true] {
                    assert_eq!(
                        menu(what, format, transparent).opened(),
                        menu(ExportWhat::Page, format, transparent)
                    );
                }
            }
        }
    }

    // ---- AC-3 format ---------------------------------------------------------

    #[test]
    fn formats_offer_their_options() {
        for (format, extension, mime) in [
            (ExportFormat::Png, "png", SafMimeType::PngImage),
            (ExportFormat::Svg, "svg", SafMimeType::SvgImage),
            (ExportFormat::Draw, "draw", SafMimeType::DrawDocument),
        ] {
            assert_eq!(format.extension(), extension);
            assert_eq!(format.mime(), mime);
        }

        for format in FORMATS {
            for what in WHATS {
                for transparent in [false, true] {
                    let menu = menu(what, format, transparent);
                    // Every format can be chosen, and changes nothing else.
                    for other in FORMATS {
                        let control = ExportControl::Format(other);
                        assert!(menu.is_enabled(control, true));
                        assert_eq!(menu.is_active(control, true), other == format);
                        assert_eq!(
                            menu.chosen(control, true),
                            ExportMenu {
                                format: other,
                                ..menu
                            }
                        );
                    }
                    // The background: PNG, and not what is on screen.
                    let offered = format == ExportFormat::Png && what != ExportWhat::Screen;
                    let control = ExportControl::Transparent;
                    assert_eq!(menu.is_enabled(control, true), offered, "{menu:?}");
                    assert_eq!(
                        menu.is_active(control, true),
                        offered && transparent,
                        "{menu:?}"
                    );
                    let expected = ExportMenu {
                        transparent: transparent != offered,
                        ..menu
                    };
                    assert_eq!(menu.chosen(control, true), expected, "{menu:?}");
                    // The request says what the panel shows.
                    let request = menu.request(ExportDestination::Folder, 0, true);
                    assert_eq!(
                        request.map(|request| request.transparent),
                        Some(offered && transparent),
                        "{menu:?}"
                    );
                }
            }
        }
    }

    // ---- AC-4 where ----------------------------------------------------------

    #[test]
    fn destinations_follow_the_format() {
        for (to, target) in [
            (ExportDestination::Gallery, FileTarget::Gallery),
            (ExportDestination::Folder, FileTarget::Folder),
            (ExportDestination::Share, FileTarget::Share),
        ] {
            assert_eq!(to.target(), target);
        }

        for (format, main) in [
            (ExportFormat::Png, ExportDestination::Gallery),
            (ExportFormat::Svg, ExportDestination::Folder),
            (ExportFormat::Draw, ExportDestination::Folder),
        ] {
            let menu = menu(ExportWhat::Selection, format, false);
            assert_eq!(menu.main_destination(), main);
            for to in DESTINATIONS {
                let control = ExportControl::To(to);
                let enabled = to != ExportDestination::Gallery || format == ExportFormat::Png;
                for has_selection in [false, true] {
                    assert_eq!(menu.is_enabled(control, has_selection), enabled);
                    assert_eq!(menu.is_active(control, has_selection), to == main);
                    // A destination is no choice of the menu.
                    assert_eq!(menu.chosen(control, has_selection), menu);
                    let expected =
                        enabled.then(|| request(menu.what_now(has_selection), format, to));
                    assert_eq!(menu.request(to, 1, has_selection), expected);
                }
            }
        }
    }

    /// T261 AC-3.
    #[test]
    fn copy_image_is_offered_for_png_only() {
        let to = ExportDestination::Clipboard;
        let control = ExportControl::To(to);
        assert_eq!(to.target(), FileTarget::Clipboard);
        for narrow in [false, true] {
            assert_eq!(control_label(control, narrow), "Copy image");
        }

        for format in FORMATS {
            for what in WHATS {
                let menu = menu(what, format, false);
                let enabled = format == ExportFormat::Png;
                assert_eq!(menu.is_enabled(control, true), enabled, "{menu:?}");
                assert!(!menu.is_active(control, true), "never the main button");
                assert_eq!(menu.chosen(control, true), menu);
                let expected = enabled.then(|| request(what, format, to));
                assert_eq!(menu.request(to, 1, true), expected, "{menu:?}");
            }
        }

        // The result, whatever the place says.
        let request = request(ExportWhat::Page, ExportFormat::Png, to);
        for place in ["", "Pictures/draw"] {
            let place = place.to_owned();
            assert_eq!(
                result_message(request, "graphs-p2.png", &FileOutcome::Done { place }),
                Some(Message::done("Image copied"))
            );
        }
        let reason = "no room".to_owned();
        assert_eq!(
            result_message(request, "graphs-p2.png", &FileOutcome::Failed { reason }),
            Some(
                Message::failed("Could not copy the image: no room")
                    .with_action(MessageAction::ExportAgain(request))
            )
        );
    }

    #[test]
    fn file_names_come_from_the_drawing_and_the_page() {
        let named = |drawing: &str, what, format| {
            file_name(drawing, request(what, format, ExportDestination::Folder))
        };

        for (what, format, name) in [
            (ExportWhat::Page, ExportFormat::Png, "graphs-p2.png"),
            (ExportWhat::Screen, ExportFormat::Png, "graphs-p2.png"),
            (
                ExportWhat::Selection,
                ExportFormat::Png,
                "graphs-p2-selection.png",
            ),
            (ExportWhat::Page, ExportFormat::Svg, "graphs-p2.svg"),
            (ExportWhat::Page, ExportFormat::Draw, "graphs.draw"),
        ] {
            assert_eq!(named("graphs", what, format), name);
        }

        // Accents stay, separators go, and a long name keeps its extension.
        assert_eq!(
            named("Lição 3", ExportWhat::Page, ExportFormat::Png),
            "Lição 3-p2.png"
        );
        assert_eq!(
            named("a/b", ExportWhat::Page, ExportFormat::Png),
            "a_b-p2.png"
        );
        let long = named(&"x".repeat(200), ExportWhat::Page, ExportFormat::Png);
        let extension = std::path::Path::new(&long).extension();
        assert!(
            long.len() <= 120 && extension == Some("png".as_ref()),
            "{long}"
        );
    }

    // ---- AC-5 result ---------------------------------------------------------

    #[test]
    fn texts_name_the_place_or_the_reason() {
        let name = "graphs-p2.png";
        let done = |place: &str| FileOutcome::Done {
            place: place.to_owned(),
        };
        let failed = |reason: &str| FileOutcome::Failed {
            reason: reason.to_owned(),
        };

        for to in DESTINATIONS {
            let request = request(ExportWhat::Page, ExportFormat::Png, to);
            let said = |outcome: &FileOutcome| result_message(request, name, outcome);
            let sent = Message::done("Sent to the share screen: graphs-p2.png");

            // Done: the place, except for the share screen.
            for (place, text) in [
                ("Pictures/draw", "Saved to Pictures/draw: graphs-p2.png"),
                ("graphs-p2 (1).png", "Saved: graphs-p2 (1).png"),
                ("", "Saved: graphs-p2.png"),
            ] {
                let expected = if to == ExportDestination::Share {
                    sent.clone()
                } else {
                    Message::done(text)
                };
                assert_eq!(said(&done(place)), Some(expected), "{to:?} {place:?}");
            }

            assert_eq!(said(&FileOutcome::Cancelled), None);

            // Failed: the reason and the button.
            for (reason, text) in [
                ("no app can open it", "Could not export: no app can open it"),
                (
                    "/files/a.png: No space left on device (os error 28)",
                    "Could not export: the storage is full",
                ),
            ] {
                assert_eq!(
                    said(&failed(reason)),
                    Some(Message::failed(text).with_action(MessageAction::ExportAgain(request)))
                );
            }
        }

        // Labels, wide and narrow.
        for (control, wide, narrow) in [
            (
                ExportControl::What(ExportWhat::Page),
                "This page",
                "This page",
            ),
            (
                ExportControl::What(ExportWhat::Screen),
                "On screen",
                "On screen",
            ),
            (
                ExportControl::What(ExportWhat::Selection),
                "Selection",
                "Selection",
            ),
            (ExportControl::Format(ExportFormat::Png), "PNG image", "PNG"),
            (
                ExportControl::Format(ExportFormat::Svg),
                "SVG vector",
                "SVG",
            ),
            (
                ExportControl::Format(ExportFormat::Draw),
                ".draw file",
                ".draw",
            ),
            (
                ExportControl::Transparent,
                "Transparent background",
                "Transparent background",
            ),
            (
                ExportControl::To(ExportDestination::Gallery),
                "Save to gallery",
                "Gallery",
            ),
            (
                ExportControl::To(ExportDestination::Folder),
                "Save to folder…",
                "Folder…",
            ),
            (
                ExportControl::To(ExportDestination::Share),
                "Share…",
                "Share…",
            ),
        ] {
            assert_eq!(control_label(control, false), wide);
            assert_eq!(control_label(control, true), narrow);
        }
    }
}
