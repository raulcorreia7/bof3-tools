// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! `bof3-edit`: cross-platform headless asset editor and Axum Studio server for Breath of Fire III.
//!
//! Runs everywhere with zero GPU/Vulkan requirement via the Axum HTTP + binary WebSocket (`B3FR`)
//! + SSE Studio server and headless CLI pipeline (`export`, `dedup`, `spritesheet`, `workflow`, `pack`).

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use bof3_studio::{Error as StudioError, api, data_dir, layers, pack, server, spritesheet, workflow, workspace};

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Studio(#[from] StudioError),
    #[error("{0}")]
    Usage(String),
}

type Result<T, E = Error> = std::result::Result<T, E>;

fn usage() {
    eprintln!(
        "BOF3 Studio (bof3-edit)\n\n\
         Usage:\n\
           bof3-edit serve [--data-dir DIR] [--workspace DIR] [--disc DIR] [--mods-dir DIR]\n\
                           [--saves-dir DIR] [--vfs-dir DIR] [--slices-dir DIR] [--static-dir DIR]\n\
                           [--bind 127.0.0.1:0] [--open]\n\
           bof3-edit export <DISC_DIR> <WORKSPACE_DIR> [--limit N]\n\
           bof3-edit dedup <WORKSPACE_DIR> [--compact]\n\
           bof3-edit spritesheet new <DIR> <ID> <FRAME_W> <FRAME_H> <FPS> <FRAME_COUNT>\n\
           bof3-edit workflow <comfyui|chainner> <upscale|pbr_maps|frame_interpolate|portrait_redraw> [INPUT] [MODEL]\n\
           bof3-edit pack <WORKSPACE_DIR> <OUT.zip> <MOD_ID> <MOD_NAME> [VERSION]\n\
           bof3-edit pack-dir <WORKSPACE_DIR> <OUT_DIR> <MOD_ID> <MOD_NAME> [VERSION]\n\
           bof3-edit sync <WORKSPACE_DIR> <MODS_ROOT> <MOD_ID> <MOD_NAME> [VERSION]\n\
           bof3-edit [DISC_DIR [WORKSPACE_DIR]]     (serves Studio API; respects BOF3_DATA_DIR)"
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
        Some("--data-dir") => cmd_serve(&args),
        Some("export") => cmd_export(&args[1..]),
        Some("dedup") => cmd_dedup(&args[1..]),
        Some("spritesheet") => cmd_spritesheet(&args[1..]),
        Some("workflow") => cmd_workflow(&args[1..]),
        Some("pack") => cmd_pack(&args[1..]),
        Some("pack-dir") => cmd_pack_dir(&args[1..]),
        Some("sync") => cmd_sync(&args[1..]),
        Some("gui") => cmd_gui(&args[1..]),
        None if data_dir::Layout::from_env().is_some() => cmd_serve(&[]),
        _ => {
            let disc = args.first().map(PathBuf::from);
            let ws_dir = args.get(1).map(PathBuf::from).unwrap_or_else(|| api::default_workspace_dir(disc.as_ref()));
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
                server::serve_with_disc(ws, "127.0.0.1:0", false, Some(disc_dir)).map_err(Error::from)
            } else {
                server::serve(ws, "127.0.0.1:0", false).map_err(Error::from)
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

fn cmd_serve(args: &[String]) -> Result<()> {
    let mut ws_dir: Option<PathBuf> = None;
    let mut opts = api::ServeOptions { bind: "127.0.0.1:0".to_string(), ..api::ServeOptions::default() };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--data-dir" if i + 1 < args.len() => {
                opts.data_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--workspace" if i + 1 < args.len() => {
                ws_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--disc" if i + 1 < args.len() => {
                opts.disc_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--mods-dir" if i + 1 < args.len() => {
                opts.mods_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--saves-dir" if i + 1 < args.len() => {
                opts.saves_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--vfs-dir" if i + 1 < args.len() => {
                opts.vfs_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--slices-dir" if i + 1 < args.len() => {
                opts.slices_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--static-dir" if i + 1 < args.len() => {
                opts.static_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--bind" if i + 1 < args.len() => {
                opts.bind = args[i + 1].clone();
                i += 2;
            }
            "--open" => {
                opts.open_browser = true;
                i += 1;
            }
            other => return Err(Error::Usage(format!("unknown serve flag: {other}"))),
        }
    }
    let layout = opts.resolve_data_dir();
    let root = ws_dir.unwrap_or_else(|| layout.as_ref().map_or_else(|| api::default_workspace_dir(opts.disc_dir.as_ref()), data_dir::Layout::default_projects_dir));
    let mut ws = workspace::Workspace::open_or_create(&root)?;
    if let Some(disc_dir) = &opts.disc_dir
        && disc_dir.join("BIN").is_dir()
    {
        let stats = ws.import_legacy_disc(disc_dir, None)?;
        println!("Imported {} assets ({} unique blobs, {} bytes saved)", stats.logical_assets, stats.unique_blobs, stats.saved_bytes);
    }
    Ok(server::serve_with_options(ws, opts)?)
}

fn cmd_export(args: &[String]) -> Result<()> {
    if args.len() < 2 {
        return Err(Error::Usage("usage: bof3-edit export <DISC_DIR> <WORKSPACE_DIR> [--limit N]".into()));
    }
    let disc = PathBuf::from(&args[0]);
    let root = PathBuf::from(&args[1]);
    let limit = if args.get(2).map(String::as_str) == Some("--limit") { args.get(3).and_then(|s| s.parse().ok()) } else { None };
    let mut ws = workspace::Workspace::open_or_create(&root)?;
    let stats = ws.import_legacy_disc(&disc, limit)?;
    println!("{}", serde_json::to_string_pretty(&stats).unwrap_or_default());
    Ok(())
}

fn cmd_dedup(args: &[String]) -> Result<()> {
    let Some(root) = args.first() else {
        return Err(Error::Usage("usage: bof3-edit dedup <WORKSPACE_DIR> [--compact]".into()));
    };
    let ws = workspace::Workspace::open_or_create(&PathBuf::from(root))?;
    let pruned = if args.iter().any(|a| a == "--compact") { ws.compact()? } else { 0 };
    let stats = ws.stats();
    println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "stats": stats, "pruned_blobs": pruned })).unwrap_or_default());
    Ok(())
}

fn cmd_spritesheet(args: &[String]) -> Result<()> {
    if args.first().map(String::as_str) != Some("new") || args.len() < 7 {
        return Err(Error::Usage("usage: bof3-edit spritesheet new <DIR> <ID> <FRAME_W> <FRAME_H> <FPS> <FRAME_COUNT>".into()));
    }
    let dir = PathBuf::from(&args[1]);
    let id = &args[2];
    let w: u32 = args[3].parse().map_err(|_| Error::Usage("invalid frame width".into()))?;
    let h: u32 = args[4].parse().map_err(|_| Error::Usage("invalid frame height".into()))?;
    let fps: u32 = args[5].parse().map_err(|_| Error::Usage("invalid fps".into()))?;
    let count: usize = args[6].parse().map_err(|_| Error::Usage("invalid frame count".into()))?;
    let mut sheet = spritesheet::SpriteSheet::new(id, w, h, fps);
    for i in 0..count {
        sheet.add_frame(&format!("frame_{i:03}"), None, None, None);
    }
    sheet.save_to_dir(&dir)?;
    println!("Wrote {} ({count} frames) to {}", sheet.id, dir.display());
    Ok(())
}

fn cmd_workflow(args: &[String]) -> Result<()> {
    if args.len() < 2 {
        return Err(Error::Usage("usage: bof3-edit workflow <comfyui|chainner> <upscale|pbr_maps|frame_interpolate|portrait_redraw> [INPUT] [MODEL]".into()));
    }
    let tool = args[0].as_str();
    let task = match args[1].as_str() {
        "upscale" => workflow::Task::Upscale,
        "pbr_maps" => workflow::Task::PbrMaps,
        "frame_interpolate" => workflow::Task::FrameInterpolate,
        "portrait_redraw" => workflow::Task::PortraitRedraw,
        other => return Err(Error::Usage(format!("unknown workflow task: {other}"))),
    };
    let input = args.get(2).map(String::as_str).unwrap_or("input.png");
    let model = args.get(3).map(String::as_str).unwrap_or("4x-AnimeSharp.pth");
    let payload = match tool {
        "comfyui" => workflow::comfyui_template(task, input, 4, model),
        "chainner" => workflow::chainner_template(task, input, "out/", model),
        other => return Err(Error::Usage(format!("unknown workflow tool: {other}"))),
    };
    println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
    Ok(())
}

fn cmd_pack(args: &[String]) -> Result<()> {
    if args.len() < 4 {
        return Err(Error::Usage("usage: bof3-edit pack <WORKSPACE_DIR> <OUT.zip> <MOD_ID> <MOD_NAME> [VERSION]".into()));
    }
    let ws = workspace::Workspace::open_or_create(&PathBuf::from(&args[0]))?;
    let out = PathBuf::from(&args[1]);
    let id = &args[2];
    let name = &args[3];
    let version = args.get(4).map(String::as_str).unwrap_or("1.0.0");
    let entries = pack::export_pack_zip(&ws, &out, id, name, version)?;
    println!("Exported {entries} entries to {}", out.display());
    Ok(())
}

fn cmd_pack_dir(args: &[String]) -> Result<()> {
    if args.len() < 4 {
        return Err(Error::Usage("usage: bof3-edit pack-dir <WORKSPACE_DIR> <OUT_DIR> <MOD_ID> <MOD_NAME> [VERSION]".into()));
    }
    let ws = workspace::Workspace::open_or_create(&PathBuf::from(&args[0]))?;
    let stack = layers::Stack::load_from_workspace(&ws)?;
    let out = PathBuf::from(&args[1]);
    let opts = pack::Options::assets_default(&args[2], &args[3], args.get(4).map(String::as_str).unwrap_or("1.0.0"));
    let report = pack::export_layered_pack_dir(&ws, &stack, &out, &opts)?;
    println!("Exported {} files ({} bytes) to {}", report.file_count, report.total_bytes, out.display());
    Ok(())
}

fn cmd_sync(args: &[String]) -> Result<()> {
    if args.len() < 4 {
        return Err(Error::Usage("usage: bof3-edit sync <WORKSPACE_DIR> <MODS_ROOT> <MOD_ID> <MOD_NAME> [VERSION]".into()));
    }
    let ws = workspace::Workspace::open_or_create(&PathBuf::from(&args[0]))?;
    let stack = layers::Stack::load_from_workspace(&ws)?;
    let mods_root = PathBuf::from(&args[1]);
    let opts = pack::Options::assets_default(&args[2], &args[3], args.get(4).map(String::as_str).unwrap_or("1.0.0"));
    let report = pack::sync_to_dev_mods_dir(&ws, &stack, &mods_root, &opts)?;
    println!("Synced {} files ({} stale removed) to {}", report.written_files, report.removed_stale_files, report.target_dir);
    Ok(())
}

fn cmd_gui(_args: &[String]) -> Result<()> {
    Err(Error::Usage("legacy GPUI window has been retired; run `bof3-edit serve` for the unified Studio HTTP/WebSocket server".into()))
}
