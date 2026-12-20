#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod app;
mod backend;
mod model;
mod storage;
mod style;
mod ui;

fn main() -> iced::Result {
    let icon = iced::window::icon::from_rgba(
        include_bytes!(concat!(env!("OUT_DIR"), "/redis-manager.rgba")).to_vec(),
        64,
        64,
    )
    .expect("the build script generates a valid 64x64 RGBA icon");
    iced::application(app::App::new, app::App::update, app::App::view)
        .title("Redis Manager")
        .theme(style::theme())
        .default_font(iced::Font::with_name("Malgun Gothic"))
        .window_size((1440.0, 940.0))
        .window(iced::window::Settings {
            icon: Some(icon),
            min_size: Some(iced::Size::new(1080.0, 720.0)),
            ..Default::default()
        })
        .subscription(app::App::subscription)
        .exit_on_close_request(false)
        .centered()
        .run()
}
