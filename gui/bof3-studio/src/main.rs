//! `bof3-edit`: cross-platform asset editor and modern studio for Breath of Fire III.
//!
//! Runs everywhere with zero GPU/Vulkan requirement via the embedded local Studio HTTP/Canvas2D
//! server and headless CLI pipeline (`export`, `dedup`, `spritesheet`, `workflow`, `pack`).
//! Build with `--features gpui` to also include the optional native Vulkan GPUI window (`gui`).

#![forbid(unsafe_code)]

#[cfg(feature = "gpui")]
mod app;
#[cfg(feature = "gpui")]
mod audio;
#[cfg(feature = "gpui")]
mod edit;
#[cfg(feature = "gpui")]
mod fonts;
#[cfg(feature = "gpui")]
mod theme;
#[cfg(feature = "gpui")]
mod view;
#[cfg(feature = "gpui")]
mod widgets;
#[cfg(feature = "gpui")]
mod window;

#[cfg(all(test, feature = "gpui"))]
#[path = "../tests/support/mod.rs"]
mod retail_support;

use std::path::PathBuf;
use std::process::ExitCode;

pub use bof3_studio::{catalog, engine_host, media, pack, project, save, save_v2, schema, server, spritesheet, studio, workflow, workspace};

fn usage() {
    eprintln!(
        "BOF3 Studio (bof3-edit)\n\n\
         Usage:\n\
           bof3-edit serve [--workspace DIR] [--disc DIR] [--static-dir DIR] [--bind 127.0.0.1:0] [--open]\n\
           bof3-edit export <DISC_DIR> <WORKSPACE_DIR> [--limit N]\n\
           bof3-edit dedup <WORKSPACE_DIR> [--compact]\n\
           bof3-edit spritesheet new <DIR> <ID> <FRAME_W> <FRAME_H> <FPS> <FRAME_COUNT>\n\
           bof3-edit workflow <comfyui|chainner> <upscale|pbr_maps|frame_interpolate|portrait_redraw> [INPUT] [MODEL]\n\
           bof3-edit pack <WORKSPACE_DIR> <OUT.pk4> <MOD_ID> <MOD_NAME> [VERSION]\n\
           bof3-edit pack-dir <WORKSPACE_DIR> <OUT_DIR> <MOD_ID> <MOD_NAME> [VERSION]\n\
           bof3-edit sync <WORKSPACE_DIR> <MODS_ROOT> <MOD_ID> <MOD_NAME> [VERSION]\n\
           bof3-edit gui [DISC_DIR [PROJECT_DIR]]   (requires --features gpui)\n\
           bof3-edit [DISC_DIR [WORKSPACE_DIR]]     (serves modern Studio UI)"
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("-h" | "--help" | "help") => {
            usage();
            Ok(())
        }
        Some("serve") => cmd_serve(&args[1..]),
        Some("export") => cmd_export(&args[1..]),
        Some("dedup") => cmd_dedup(&args[1..]),
        Some("spritesheet") => cmd_spritesheet(&args[1..]),
        Some("workflow") => cmd_workflow(&args[1..]),
        Some("pack") => cmd_pack(&args[1..]),
        Some("pack-dir") => cmd_pack_dir(&args[1..]),
        Some("sync") => cmd_sync(&args[1..]),
        Some("gui") => cmd_gui(&args[1..]),
        _ => {
            let disc = args.first().map(PathBuf::from);
            let ws_dir = args.get(1).map(PathBuf::from).unwrap_or_else(|| server::default_workspace_dir(disc.as_ref()));
            let mut ws = match workspace::Workspace::open_or_create(&ws_dir) {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("bof3-edit: {e}");
                    return ExitCode::FAILURE;
                }
            };
            if let Some(disc_dir) = disc.clone().filter(|p| p.is_dir()) {
                if ws.index.assets.is_empty()
                    && let Err(e) = ws.import_legacy_disc(&disc_dir, Some(32))
                {
                    eprintln!("bof3-edit: import warning: {e}");
                }
                server::serve_with_disc(ws, "127.0.0.1:0", false, Some(disc_dir))
            } else {
                server::serve(ws, "127.0.0.1:0", false)
            }
        }
    };
    if let Err(err) = result {
        eprintln!("bof3-edit: {err}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn cmd_serve(args: &[String]) -> Result<(), String> {
    let mut ws_dir: Option<PathBuf> = None;
    let mut disc: Option<PathBuf> = None;
    let mut static_dir: Option<PathBuf> = None;
    let mut bind = "127.0.0.1:0".to_string();
    let mut open_browser = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--workspace" if i + 1 < args.len() => {
                ws_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--disc" if i + 1 < args.len() => {
                disc = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--static-dir" if i + 1 < args.len() => {
                static_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--bind" if i + 1 < args.len() => {
                bind = args[i + 1].clone();
                i += 2;
            }
            "--open" => {
                open_browser = true;
                i += 1;
            }
            other => return Err(format!("unknown serve flag: {other}")),
        }
    }
    let root = ws_dir.unwrap_or_else(|| server::default_workspace_dir(disc.as_ref()));
    let mut ws = workspace::Workspace::open_or_create(&root)?;
    if let Some(disc_dir) = &disc {
        let stats = ws.import_legacy_disc(disc_dir, None)?;
        println!("Imported {} assets ({} unique blobs, {} bytes saved)", stats.logical_assets, stats.unique_blobs, stats.saved_bytes);
    }
    server::serve_with_options(ws, server::ServeOptions { bind, open_browser, disc_dir: disc, static_dir })
}

fn cmd_export(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err("usage: bof3-edit export <DISC_DIR> <WORKSPACE_DIR> [--limit N]".into());
    }
    let disc = PathBuf::from(&args[0]);
    let root = PathBuf::from(&args[1]);
    let limit = if args.get(2).map(String::as_str) == Some("--limit") { args.get(3).and_then(|s| s.parse().ok()) } else { None };
    let mut ws = workspace::Workspace::open_or_create(&root)?;
    let stats = ws.import_legacy_disc(&disc, limit)?;
    println!("{}", serde_json::to_string_pretty(&stats).unwrap_or_default());
    Ok(())
}

fn cmd_dedup(args: &[String]) -> Result<(), String> {
    let Some(root) = args.first() else {
        return Err("usage: bof3-edit dedup <WORKSPACE_DIR> [--compact]".into());
    };
    let ws = workspace::Workspace::open_or_create(&PathBuf::from(root))?;
    let pruned = if args.iter().any(|a| a == "--compact") { ws.compact()? } else { 0 };
    let stats = ws.stats();
    println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "stats": stats, "pruned_blobs": pruned })).unwrap_or_default());
    Ok(())
}

fn cmd_spritesheet(args: &[String]) -> Result<(), String> {
    if args.first().map(String::as_str) != Some("new") || args.len() < 7 {
        return Err("usage: bof3-edit spritesheet new <DIR> <ID> <FRAME_W> <FRAME_H> <FPS> <FRAME_COUNT>".into());
    }
    let dir = PathBuf::from(&args[1]);
    let id = &args[2];
    let w: u32 = args[3].parse().map_err(|_| "invalid frame width".to_string())?;
    let h: u32 = args[4].parse().map_err(|_| "invalid frame height".to_string())?;
    let fps: u32 = args[5].parse().map_err(|_| "invalid fps".to_string())?;
    let count: usize = args[6].parse().map_err(|_| "invalid frame count".to_string())?;
    let mut sheet = spritesheet::SpriteSheet::new(id, w, h, fps);
    for i in 0..count {
        sheet.add_frame(&format!("frame_{i:03}"), None, None, None);
    }
    sheet.save_to_dir(&dir)?;
    println!("Wrote {} ({count} frames) to {}", sheet.id, dir.display());
    Ok(())
}

fn cmd_workflow(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err("usage: bof3-edit workflow <comfyui|chainner> <upscale|pbr_maps|frame_interpolate|portrait_redraw> [INPUT] [MODEL]".into());
    }
    let tool = args[0].as_str();
    let task = match args[1].as_str() {
        "upscale" => workflow::WorkflowTask::Upscale,
        "pbr_maps" => workflow::WorkflowTask::PbrMaps,
        "frame_interpolate" => workflow::WorkflowTask::FrameInterpolate,
        "portrait_redraw" => workflow::WorkflowTask::PortraitRedraw,
        other => return Err(format!("unknown workflow task: {other}")),
    };
    let input = args.get(2).map(String::as_str).unwrap_or("input.png");
    let model = args.get(3).map(String::as_str).unwrap_or("4x-AnimeSharp.pth");
    let payload = match tool {
        "comfyui" => workflow::comfyui_template(task, input, 4, model),
        "chainner" => workflow::chainner_template(task, input, "out/", model),
        other => return Err(format!("unknown workflow tool: {other}")),
    };
    println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
    Ok(())
}

fn cmd_pack(args: &[String]) -> Result<(), String> {
    if args.len() < 4 {
        return Err("usage: bof3-edit pack <WORKSPACE_DIR> <OUT.pk4> <MOD_ID> <MOD_NAME> [VERSION]".into());
    }
    let ws = workspace::Workspace::open_or_create(&PathBuf::from(&args[0]))?;
    let out = PathBuf::from(&args[1]);
    let id = &args[2];
    let name = &args[3];
    let version = args.get(4).map(String::as_str).unwrap_or("1.0.0");
    let entries = pack::export_pk4(&ws, &out, id, name, version)?;
    println!("Exported {entries} entries to {}", out.display());
    Ok(())
}

fn cmd_pack_dir(args: &[String]) -> Result<(), String> {
    if args.len() < 4 {
        return Err("usage: bof3-edit pack-dir <WORKSPACE_DIR> <OUT_DIR> <MOD_ID> <MOD_NAME> [VERSION]".into());
    }
    let ws = workspace::Workspace::open_or_create(&PathBuf::from(&args[0]))?;
    let stack = studio::LayerStack::load_from_workspace(&ws)?;
    let out = PathBuf::from(&args[1]);
    let opts = pack::PackOptions::assets_default(&args[2], &args[3], args.get(4).map(String::as_str).unwrap_or("1.0.0"));
    let report = pack::export_layered_pack_dir(&ws, &stack, &out, &opts)?;
    println!("Exported {} files ({} bytes) to {}", report.file_count, report.total_bytes, out.display());
    Ok(())
}

fn cmd_sync(args: &[String]) -> Result<(), String> {
    if args.len() < 4 {
        return Err("usage: bof3-edit sync <WORKSPACE_DIR> <MODS_ROOT> <MOD_ID> <MOD_NAME> [VERSION]".into());
    }
    let ws = workspace::Workspace::open_or_create(&PathBuf::from(&args[0]))?;
    let stack = studio::LayerStack::load_from_workspace(&ws)?;
    let mods_root = PathBuf::from(&args[1]);
    let opts = pack::PackOptions::assets_default(&args[2], &args[3], args.get(4).map(String::as_str).unwrap_or("1.0.0"));
    let report = pack::sync_to_dev_mods_dir(&ws, &stack, &mods_root, &opts)?;
    println!("Synced {} files ({} stale removed) to {}", report.written_files, report.removed_stale_files, report.target_dir);
    Ok(())
}

#[cfg(feature = "gpui")]
fn cmd_gui(args: &[String]) -> Result<(), String> {
    use gpui::{App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
    use std::cell::Cell;
    use std::rc::Rc;

    let disc = args.first().map(PathBuf::from);
    let folder = args.get(1).map(PathBuf::from);
    let failed = Rc::new(Cell::new(false));
    let opened = Rc::clone(&failed);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let started = std::panic::catch_unwind(Application::new);
    std::panic::set_hook(hook);
    let application = started.map_err(|_| "cannot start Vulkan GPUI window; run `bof3-edit serve` for the cross-platform Studio UI".to_string())?;
    application.run(move |cx: &mut App| {
        fonts::install(cx);
        let bounds = Bounds::centered(None, size(px(1400.0), px(860.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(800.0), px(500.0))),
            titlebar: Some(TitlebarOptions { title: Some("BOF3 Studio".into()), ..Default::default() }),
            app_id: Some("bof3-edit".into()),
            ..Default::default()
        };
        let window = cx.open_window(options, |window, cx| {
            let editor = cx.new(|cx| app::Editor::new(disc, folder, cx));
            editor.read(cx).focus.focus(window);
            let closing = editor.clone();
            window.on_window_should_close(cx, move |window, cx| closing.update(cx, |editor, cx| editor.should_close(window, cx)));
            editor
        });
        match window {
            Ok(_) => cx.activate(true),
            Err(error) => {
                eprintln!("bof3-edit: cannot open a window: {error}");
                opened.set(true);
                cx.quit();
            }
        }
    });
    if failed.get() { Err("window failed to open".into()) } else { Ok(()) }
}

#[cfg(not(feature = "gpui"))]
fn cmd_gui(_args: &[String]) -> Result<(), String> {
    Err("native GPUI window is disabled in this build (rebuild with `--features gpui`), or run `bof3-edit serve` for the cross-platform Studio UI".into())
}
