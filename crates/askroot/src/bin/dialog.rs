//! The dialog: the prompt on stdin, `approve` or `deny` on stdout. Run by
//! the `sandpad` process supervising a `-p root` sandbox, once per request.
//! Closing the window denies.

use std::io::{self, Read};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::keyboard::{self, key::Named, Key};
use iced::widget::{button, column, container, row, text};
use iced::{window, Color, Element, Length, Size, Subscription, Task, Theme};
use sandpad_askroot::Prompt;

/// Why the dialog asked nobody.
#[derive(Debug, thiserror::Error)]
enum DialogError {
    #[error("cannot read the prompt")]
    Read { source: io::Error },
    #[error(transparent)]
    Window(#[from] iced::Error),
}

impl DialogError {
    /// A prompt that cannot be read is a failed run. A window that cannot
    /// be shown denies, as closing it does: the answer is given.
    fn exit_status(&self) -> ExitCode {
        match self {
            DialogError::Read { .. } => ExitCode::FAILURE,
            DialogError::Window(_) => ExitCode::SUCCESS,
        }
    }
}

/// The answer is printed whatever happens: no answer would be read as a
/// broken dialog, and anything but approval denies.
fn main() -> ExitCode {
    match run() {
        Ok(approved) => {
            println!("{}", if approved { "approve" } else { "deny" });
            ExitCode::SUCCESS
        }
        Err(error) => {
            let status = error.exit_status();
            eprintln!("sandpad-askroot-dialog: {:#}", eyre::Report::new(error));
            println!("deny");
            status
        }
    }
}

/// Read the prompt and ask; true when approved.
fn run() -> Result<bool, DialogError> {
    let mut text = String::new();
    io::stdin()
        .read_to_string(&mut text)
        .map_err(|source| DialogError::Read { source })?;
    ask(Prompt::parse(&text))
}

/// The answer outlives the runtime: stored where `ask` reads it back.
static APPROVED: AtomicBool = AtomicBool::new(false);

struct Dialog {
    prompt: Prompt,
    focused: Choice,
}

impl Dialog {
    fn new(prompt: Prompt) -> Self {
        Self {
            prompt,
            focused: Choice::Deny,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    Approve,
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Message {
    Answer(bool),
    SwitchFocus,
    Activate,
}

/// Show the window; true when approved. Must run on the main thread.
fn ask(prompt: Prompt) -> Result<bool, DialogError> {
    iced::application(move || Dialog::new(prompt.clone()), update, view)
        .title("Sandbox root request")
        .subscription(|_| subscription())
        .window(window::Settings {
            size: Size::new(560.0, 300.0),
            position: window::Position::Centered,
            resizable: false,
            level: window::Level::AlwaysOnTop,
            ..window::Settings::default()
        })
        .run()?;
    Ok(APPROVED.load(Ordering::SeqCst))
}

fn subscription() -> Subscription<Message> {
    keyboard::listen().filter_map(keyboard_message)
}

fn keyboard_message(event: keyboard::Event) -> Option<Message> {
    let keyboard::Event::KeyPressed {
        key,
        modifiers,
        repeat: false,
        ..
    } = event
    else {
        return None;
    };
    if modifiers.control() || modifiers.alt() || modifiers.logo() {
        return None;
    }
    match key.as_ref() {
        Key::Named(
            Named::ArrowLeft | Named::ArrowRight | Named::ArrowUp | Named::ArrowDown | Named::Tab,
        ) => Some(Message::SwitchFocus),
        Key::Named(Named::Enter | Named::Space) | Key::Character(" ") => Some(Message::Activate),
        Key::Named(Named::Escape) => Some(Message::Answer(false)),
        _ => None,
    }
}

fn update(state: &mut Dialog, message: Message) -> Task<Message> {
    match message {
        Message::SwitchFocus => {
            state.focused = match state.focused {
                Choice::Approve => Choice::Deny,
                Choice::Deny => Choice::Approve,
            };
            Task::none()
        }
        Message::Activate => update(state, Message::Answer(state.focused == Choice::Approve)),
        Message::Answer(approve) => {
            APPROVED.store(approve, Ordering::SeqCst);
            iced::exit()
        }
    }
}

fn button_style(theme: &Theme, status: button::Status, focused: bool) -> button::Style {
    let mut style = if focused {
        button::primary(theme, status)
    } else {
        button::secondary(theme, status)
    };
    style.border.width = 2.0;
    style.border.color = if focused {
        style.text_color
    } else {
        Color::TRANSPARENT
    };
    style
}

fn view(state: &Dialog) -> Element<'_, Message> {
    let p = &state.prompt;
    let heading = format!(
        "{} in sandbox \"{}\" asks for root inside the sandbox.",
        p.app, p.box_name
    );
    let detail = column![
        row![text("Command: ").size(14), text(&p.command).size(14)],
        row![text("Directory: ").size(14), text(&p.cwd).size(14)],
        row![text("User: ").size(14), text(&p.user).size(14)],
    ]
    .spacing(4);
    let note = text(
        "Root here means write access to the sandbox's own system layer \
         (its usr, etc, opt, var). The host is not affected.",
    )
    .size(13);
    let buttons = row![
        button(text("Approve sandboxed root access"))
            .on_press(Message::Answer(true))
            .style(move |theme, status| button_style(
                theme,
                status,
                state.focused == Choice::Approve
            )),
        button(text("Deny"))
            .on_press(Message::Answer(false))
            .style(move |theme, status| button_style(theme, status, state.focused == Choice::Deny)),
    ]
    .spacing(16);
    container(
        column![
            text(heading).size(16),
            detail,
            note,
            buttons,
            text("Arrow keys / Tab to choose; Enter / Space to activate").size(12),
        ]
        .spacing(16)
        .padding(20),
    )
    .center_x(Length::Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key) -> keyboard::Event {
        keyboard::Event::KeyPressed {
            modified_key: key.clone(),
            key,
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::NONE,
            text: None,
            repeat: false,
        }
    }

    /// The task `update` returns is the runtime's to run; a test reads the
    /// state the message left.
    fn send(dialog: &mut Dialog, message: Message) {
        drop(update(dialog, message));
    }

    fn press_key(dialog: &mut Dialog, named: Named) {
        send(dialog, keyboard_message(press(Key::Named(named))).unwrap());
    }

    #[test]
    fn keyboard_navigation_activates_the_highlighted_choice() {
        let mut dialog = Dialog::new(Prompt::default());
        assert_eq!(dialog.focused, Choice::Deny);
        press_key(&mut dialog, Named::Enter);
        assert!(!APPROVED.load(Ordering::SeqCst));
        for key in [
            Named::ArrowLeft,
            Named::ArrowRight,
            Named::ArrowUp,
            Named::ArrowDown,
            Named::Tab,
        ] {
            press_key(&mut dialog, key);
            assert_eq!(dialog.focused, Choice::Approve);
            press_key(&mut dialog, Named::Space);
            assert!(APPROVED.load(Ordering::SeqCst));
            press_key(&mut dialog, key);
            assert_eq!(dialog.focused, Choice::Deny);
            press_key(&mut dialog, Named::Enter);
            assert!(!APPROVED.load(Ordering::SeqCst));
        }
        send(&mut dialog, Message::Answer(true));
        press_key(&mut dialog, Named::Escape);
        assert!(!APPROVED.load(Ordering::SeqCst));
        let mut repeated = press(Key::Named(Named::Enter));
        if let keyboard::Event::KeyPressed { repeat, .. } = &mut repeated {
            *repeat = true;
        }
        assert_eq!(keyboard_message(repeated), None);
        assert_eq!(keyboard_message(press(Key::Character("x".into()))), None);
    }

    #[test]
    fn focus_is_distinct_in_light_and_dark_themes() {
        for theme in [Theme::Light, Theme::Dark] {
            let focused = button_style(&theme, button::Status::Active, true);
            let other = button_style(&theme, button::Status::Active, false);
            assert_ne!(focused.background, other.background);
            assert_ne!(focused.border.color, other.border.color);
            assert_ne!(focused.border.color, Color::TRANSPARENT);
            assert_eq!(focused.border.width, other.border.width);
        }
    }
}
