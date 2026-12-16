//! Home screen and its floating mascot.
use crate::palette;
use crate::{App, Element, Fill, MONO, Message, color, control_style, icon, icons, quiet, runtime};
use iced::widget::{button, column, container, row, scrollable, space, stack, text, text_input};
#[path = "home_mascot.rs"]
mod mascot;
pub(crate) use mascot::Mascot;

const CARD_WIDTH: f32 = 864.;

fn history_scrollbar(theme: &iced::Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scrollable::default(theme, status);
    let active = matches!(
        status,
        scrollable::Status::Hovered {
            is_vertical_scrollbar_hovered: true,
            ..
        } | scrollable::Status::Dragged {
            is_vertical_scrollbar_dragged: true,
            ..
        }
    );
    style.vertical_rail.background = None;
    style.vertical_rail.scroller.background = color(if active {
        palette::ACCENT
    } else {
        palette::SCROLL_THUMB
    })
    .into();
    style.vertical_rail.scroller.border = iced::border::rounded(2);
    style
}

fn action(
    glyph: &'static str,
    label: &'static str,
    message: Message,
    primary: bool,
) -> Element<'static, Message> {
    button(
        row![
            icon(glyph, 18),
            text(label).size(14),
            space::horizontal(),
            icon("arrow_forward", 15),
        ]
        .spacing(10)
        .height(Fill)
        .align_y(iced::Center),
    )
    .width(Fill)
    .height(43)
    .padding([0, 12])
    .on_press(message)
    .style(move |_, status| {
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (fill, border) = match (primary, hover) {
            (true, true) => (0x11639a, 0x8cccf4),
            (true, false) => (palette::ACTIVE, 0x5f9ac0),
            (false, true) => (palette::HOVER, 0x6aa2c5),
            (false, false) => (palette::PANEL, palette::BORDER),
        };
        button::Style {
            background: Some(
                color(fill)
                    .scale_alpha(if hover { 0.87 } else { 0.72 })
                    .into(),
            ),
            border: iced::border::rounded(8).width(1).color(color(border)),
            text_color: color(palette::TEXT),
            ..Default::default()
        }
    })
    .into()
}

impl App {
    pub(crate) fn home_background(&self) -> Element<'static, Message> {
        mascot::glow(self.pointer)
    }

    pub(crate) fn home_view(&self) -> Element<'_, Message> {
        iced::widget::responsive(move |size| {
            let board_width = (size.width - 40.).clamp(250., CARD_WIDTH);
            let compact = board_width < 535.;
            let mascot_size = (size.height * 0.38).clamp(108., if compact { 142. } else { 240. });
            let title: Element<'_, Message> = if self.clone_form.is_some() {
                text("Clone repository")
                    .size(if compact { 32 } else { 42 })
                    .color(color(palette::TEXT))
                    .into()
            } else {
                iced::widget::image(self.wordmark.clone())
                    .crop(iced::Rectangle {
                        x: 18,
                        y: 36,
                        width: 686,
                        height: 178,
                    })
                    .width(if compact { 152 } else { 202 })
                    .height(if compact { 40 } else { 53 })
                    .into()
            };
            let mut intro = column![title].spacing(12).width(Fill);
            if let Some(form) = &self.clone_form {
                let ready =
                    !self.cloning && !form.url.trim().is_empty() && !form.name.trim().is_empty();
                intro = intro
                    .push(
                        text_input("Repository URL", &form.url)
                            .on_input(Message::CloneUrl)
                            .padding(9),
                    )
                    .push(
                        text_input("New folder name", &form.name)
                            .on_input(Message::CloneName)
                            .padding(9),
                    )
                    .push(
                        row![
                            button(
                                text(if self.cloning {
                                    "Cloning…"
                                } else {
                                    "Choose destination"
                                })
                                .size(13)
                            )
                            .padding([8, 12])
                            .on_press_maybe(ready.then_some(Message::CloneSubmit)),
                            quiet("Cancel", Message::Home),
                        ]
                        .spacing(7)
                        .align_y(iced::Center),
                    );
            } else {
                intro = intro
                    .push(
                        text("Files, terminals, and agents for your project.")
                            .size(14)
                            .color(color(palette::SECONDARY)),
                    )
                    .push(space::vertical().height(2))
                    .push(action("open", "Open project", Message::OpenProject, true))
                    .push(action(
                        "branch",
                        "Clone repository",
                        Message::ShowClone,
                        false,
                    ));
            }

            let mascot = self.mascot.view(mascot_size);
            let hero: Element<'_, Message> = if compact {
                column![mascot, intro]
                    .align_x(iced::Center)
                    .spacing(14)
                    .width(Fill)
                    .into()
            } else {
                row![
                    container(intro).width(iced::Length::Fixed(324_f32.min(board_width * 0.52))),
                    space::horizontal(),
                    container(mascot).center_x(mascot_size + 20.),
                ]
                .spacing(18)
                .align_y(iced::Center)
                .width(Fill)
                .into()
            };

            let hero_content =
                container(hero)
                    .width(Fill)
                    .padding(if compact { [16, 18] } else { [19, 30] });
            let hero = container(
                stack![hero_content]
                    .push_under(container(self.mascot.streaks()).padding(6))
                    .width(Fill)
                    .clip(true),
            )
            .width(Fill)
            .style(|_| {
                let gradient = iced::gradient::Linear::new(iced::Radians(1.22))
                    .add_stop(0., color(palette::SIDEBAR))
                    .add_stop(0.56, color(palette::PANEL))
                    .add_stop(1., color(palette::HOVER));
                iced::widget::container::Style::default()
                    .background(iced::Gradient::from(gradient))
                    .border(
                        iced::border::rounded(16)
                            .width(1)
                            .color(color(palette::BORDER)),
                    )
            });

            let mut projects = column![].width(Fill).spacing(2);
            for path in &self.recents {
                let name = path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy();
                let full = runtime::display_path(path);
                let room = board_width - 88.;
                let label = row![
                    icons::jetbrains(crate::entry_icon(&name, true), 19),
                    column![
                        text(crate::editor::compact_label(&name, room, 13.))
                            .size(13)
                            .font(MONO),
                        text(crate::editor::compact_label(&full, room, 11.))
                            .size(11)
                            .font(MONO)
                            .color(color(palette::SECONDARY)),
                    ]
                    .spacing(3)
                    .width(Fill)
                    .clip(true),
                    icon("chevron", 15),
                ]
                .spacing(10)
                .align_y(iced::Center)
                .width(Fill)
                .clip(true);
                projects = projects.push(crate::editor::editor_hint(
                    button(label)
                        .width(Fill)
                        .padding([8, 10])
                        .style(|_, status| control_style(status, false))
                        .on_press(Message::Project(Some(path.clone()))),
                    full,
                ));
            }
            if self.recents.is_empty() {
                projects = projects.push(
                    container(
                        text("Projects you open will appear here.")
                            .size(13)
                            .color(color(palette::SECONDARY)),
                    )
                    .padding([12, 10]),
                );
            }
            let history: Element<'_, Message> = if self.recents.is_empty() {
                projects.into()
            } else {
                let history_height = (self.recents.len().min(6) as f32 * 52. + 3.).min(313.);
                container(
                    scrollable(projects)
                        .width(Fill)
                        .height(Fill)
                        .direction(scrollable::Direction::Vertical(
                            scrollable::Scrollbar::new()
                                .width(8)
                                .scroller_width(4)
                                .spacing(4),
                        ))
                        .style(history_scrollbar),
                )
                .height(Fill)
                .max_height(history_height)
                .width(Fill)
                .clip(true)
                .into()
            };
            let recent = container(history).padding(4).width(Fill).style(|_| {
                iced::widget::container::Style::default()
                    .background(color(palette::SIDEBAR).scale_alpha(0.76))
                    .border(
                        iced::border::rounded(10)
                            .width(1)
                            .color(color(palette::DIVIDER)),
                    )
            });

            let mut page = column![hero].spacing(12).width(board_width).height(Fill);
            if self.clone_form.is_none() {
                page = page
                    .push(text("Recent projects").size(17).color(color(palette::TEXT)))
                    .push(recent)
                    .push(quiet("Delete previous versions…", Message::Cleanup));
            }
            container(page)
                .center_x(Fill)
                .height(Fill)
                .clip(true)
                .padding(iced::Padding {
                    top: (size.height * 0.07).clamp(14., 56.),
                    bottom: 10.,
                    ..Default::default()
                })
                .into()
        })
        .into()
    }
}
