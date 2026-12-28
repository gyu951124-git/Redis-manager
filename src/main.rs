#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod app;
mod backend;
mod database;
mod model;
mod storage;
mod style;
mod ui;

#[cfg(test)]
mod render_tests;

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
        .window(iced::window::Settings {
            icon: Some(icon),
            size: iced::Size::new(1200.0, 780.0),
            min_size: Some(iced::Size::new(900.0, 540.0)),
            ..Default::default()
        })
        .subscription(app::App::subscription)
        .exit_on_close_request(false)
        .centered()
        .run()
}
