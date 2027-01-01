#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anim;
mod editor;
mod icons;
mod syntax;
mod theme;
mod win32;
mod workbench;

use std::path::PathBuf;
use workbench::CowCodeApp;

fn main() -> eframe::Result<()> {
    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);
    let icon = build_cowcode_icon();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("CowCode")
            .with_inner_size([1380.0, 870.0])
            .with_min_inner_size([740.0, 500.0])
            .with_decorations(false)
            .with_transparent(cfg!(windows))
            .with_icon(icon),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "CowCode",
        options,
        Box::new(move |cc| Ok(Box::new(CowCodeApp::new(cc, initial_path)))),
    )
}

fn build_cowcode_icon() -> egui::IconData {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let idx = (y * size + x) * 4;
            let fx = x as f32 / (size - 1) as f32;
            let fy = y as f32 / (size - 1) as f32;

            // Apple-style squircle badge
            let dx = (fx - 0.5).abs();
            let dy = (fy - 0.5).abs();
            let dist = (dx.powf(4.0) + dy.powf(4.0)).powf(0.25);
            if dist <= 0.48 {
                let mut r = (24.0 + fx * 38.0 + (1.0 - fy) * 18.0) as u8;
                let mut g = (98.0 + (1.0 - fy) * 70.0) as u8;
                let mut b = (224.0 + fy * 25.0) as u8;

                // Stylized minimal CowCode horns + C emblem in crisp ivory
                let cx = fx - 0.5;
                let cy = fy - 0.54;
                let ring = (cx * cx + cy * cy).sqrt();
                let in_c = (0.14..=0.25).contains(&ring) && cx < 0.14;
                let left_horn =
                    ((fx - 0.25).powi(2) * 2.5 + (fy - 0.27).powi(2) * 3.5) < 0.045 && fx < 0.36;
                let right_horn =
                    ((fx - 0.75).powi(2) * 2.5 + (fy - 0.27).powi(2) * 3.5) < 0.045 && fx > 0.64;

                if in_c || left_horn || right_horn {
                    r = 248;
                    g = 250;
                    b = 255;
                }

                let edge_alpha = if dist > 0.45 {
                    ((0.48 - dist) / 0.03 * 255.0).clamp(0.0, 255.0) as u8
                } else {
                    255
                };
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = edge_alpha;
            }
        }
    }
    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}
