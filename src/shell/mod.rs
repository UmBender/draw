//! The shell layer: window, input translation, rendering and toolbar over
//! `draw-sys` and `draw-gfx`.

pub mod app;
pub mod autosave;
pub mod back;
pub mod backend;
pub mod canvas_menu;
pub mod clicks;
pub mod command_palette;
pub mod crash;
pub mod diag;
pub mod drawing_menu;
pub mod drawing_store;
pub mod drawings;
pub mod drawings_screen;
pub mod eraser_pace;
pub mod export;
pub mod export_menu;
pub mod file;
pub mod gesture_guide;
pub mod glyphs;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod gpu_native;
pub mod hold;
pub mod image_edit;
pub mod image_source;
pub mod incoming;
pub mod input_map;
pub mod insert_menu;
pub mod message;
pub mod minimap;
pub mod options;
pub mod page_image;
pub mod page_images;
pub mod pages_panel;
pub mod paths;
pub mod pdf_chooser;
pub mod pdf_source;
#[cfg(feature = "pdf")]
pub mod pdfium;
#[cfg(any(target_os = "linux", windows))]
pub mod preflight;
pub mod recording;
pub mod render;
pub mod render_ctx;
pub mod retained;
pub mod session;
pub mod settings;
pub mod sheet;
pub mod tablet;
pub mod tablet_ui;
pub mod text_selection;
pub mod tool_options;
pub mod toolbar;
pub mod touch;
pub mod ui_shapes;
pub mod ui_text;
