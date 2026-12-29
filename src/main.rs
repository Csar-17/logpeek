#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod task;
mod ui;

use eframe::{egui, egui_wgpu::WgpuSetup, wgpu};
use std::sync::Arc;

fn main() -> eframe::Result {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1110.0, 710.0])
            .with_min_inner_size([750.0, 340.0]),
        ..Default::default()
    };

    // La última entrada del ICO es el PNG de 256 px. Compartirlo con el recurso PE.
    let icon = include_bytes!("../assets/icon.ico");
    let count = u16::from_le_bytes([icon[4], icon[5]]) as usize;
    if let Some(Ok(png)) = icon
        .get(6 + count * 16 - 4..6 + count * 16)
        .map(<[u8; 4]>::try_from)
        && let Some(data) = icon.get(u32::from_le_bytes(png) as usize..)
        && let Ok(icon) = eframe::icon_data::from_png_bytes(data)
    {
        options.viewport = options.viewport.with_icon(icon);
    }

    // WgpuSetup ya interpreta WGPU_BACKEND. Sin preferencia explícita elegir
    // GL si puede presentar en esta ventana, conservando los demás adaptadores.
    if std::env::var_os("WGPU_BACKEND").is_none()
        && let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup
    {
        setup.native_adapter_selector = Some(Arc::new(|adapters, surface| {
            adapters
                .iter()
                .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
                .min_by_key(|a| {
                    let info = a.get_info();
                    (
                        info.device_type == wgpu::DeviceType::Cpu,
                        info.backend != wgpu::Backend::Gl,
                    )
                })
                .cloned()
                .ok_or_else(|| "No hay adaptadores gráficos compatibles".into())
        }));
    }
    eframe::run_native(
        "LogPeek",
        options,
        Box::new(|cc| {
            Ok(Box::new(app::LogPeek::new(
                &cc.egui_ctx,
                std::env::args_os().skip(1).map(Into::into),
            )))
        }),
    )
}
