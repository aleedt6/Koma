//! AnimePlayer: aplicación nativa de escritorio para explorar y ver anime.
//! Rust + egui/eframe (glow/OpenGL) + libmpv Render API + Tokio + SQLite.

pub mod app;
pub mod core;
pub mod database;
pub mod models;
pub mod player;
pub mod providers;
pub mod services;
pub mod ui;
