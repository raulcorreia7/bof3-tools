//! Decoded area data read from a map bundle, its sibling entries, and executable field tables.

use bof3_emi::replay::Vram;
use bof3_emi::texture::scene::resolve;
use bof3_formats::encounter::EncounterBlock;
use bof3_formats::field::setup::{self, Placement, Record};
use bof3_formats::field::{Executable, FACINGS, PROGRAM_ADDRESS, Zone, facing_scripts};
use bof3_formats::map::draw::{CELL_UNITS, Quad, quads};
use bof3_formats::map::terrain::HEIGHT_SCALE;
use bof3_formats::map::{CELL_BYTES, MapBundle};
use bof3_formats::scene::{SceneRecord, SceneTable};

/// The load addresses of the area entries the view reads beside the bundle: the packed battle grid
/// (`func_801C6FD4`), the scene table (`Area_FindSceneRecord`) and the encounter block
/// (`Area_PickEncounter`).
pub const BATTLE_GRID: u32 = 0x8003_2000;
pub const SCENE_TABLE: u32 = 0x800E_3800;
pub const ENCOUNTERS: u32 = 0x800E_4000;

/// One record of the setup stream that places an actor, with the scene record its id names.
#[derive(Clone, Debug)]
pub struct Actor {
    pub record: Record,
    pub placement: Placement,
    pub scene: Option<SceneRecord>,
}

/// The entries of one area the view reads.
pub struct Sources<'a> {
    pub bundle: &'a [u8],
    /// Every entry of the archive, by index: its load address and current payload.
    pub entries: Vec<(u32, &'a [u8])>,
    /// The area's index in the executable's tables, when the archive is an area.
    pub area: Option<usize>,
    /// `SLUS_004.22`, and the game code image of `ETC/GAME.EMI`, when the disc has them.
    pub exe: Option<&'a [u8]>,
    pub game_code: Option<&'a [u8]>,
    /// The VRAM of the area's scene and the scene's name, when a scene replays it.
    pub vram: Option<(&'a Vram, &'a str)>,
}

/// Everything the view decoded from one area.
pub struct Area {
    pub bundle: MapBundle,
    pub quads: Vec<Quad>,
    /// The VRAM words the tiles read; empty when no scene replays the area.
    pub vram: Vec<u16>,
    pub scene_name: Option<String>,
    /// Drawn quads whose page or CLUT row the replay does not write.
    pub unwritten: usize,
    /// The battle grid entry, the area program entry and the encounter block entry: index and bytes.
    pub battle: Option<(usize, Vec<u8>)>,
    pub program: Option<(usize, Vec<u8>)>,
    pub encounters: Option<(usize, Vec<u8>)>,
    pub scenes: Vec<SceneRecord>,
    /// The setup stream's actors, or why they cannot be read.
    pub actors: Result<Vec<Actor>, String>,
    pub zones: Result<Vec<Zone>, String>,
    /// `g_FacingSteps`, in 16.16 cells, and `D_801C839C`.
    pub facings: Option<[[i32; 2]; FACINGS]>,
    pub facing_scripts: Option<[[u8; 2]; FACINGS]>,
}

impl Area {
    /// Decodes an area from its entries.
    pub fn read(sources: &Sources<'_>) -> Result<Self, String> {
        let bundle = MapBundle::decode(sources.bundle).map_err(|error| error.to_string())?;
        let quads = quads(&bundle);
        let entry = |address: u32| sources.entries.iter().position(|&(load, _)| load == address).map(|index| (index, sources.entries[index].1));

        let (vram, scene_name, unwritten) = match sources.vram {
            Some((vram, name)) => {
                let unwritten = quads.iter().filter_map(|quad| quad.tile).filter(|tile| resolve(vram, tile.page[0], tile.page[1], tile.clut, tile.depth).is_none()).count();
                (vram.words().to_vec(), Some(name.to_string()), unwritten)
            }
            None => (Vec::new(), None, 0),
        };

        let exe = match sources.exe.map(Executable::new) {
            Some(Ok(exe)) => Ok(exe),
            Some(Err(error)) => Err(error.to_string()),
            None => Err("SLUS_004.22 is not in the disc folder".to_string()),
        };
        let area = sources.area.ok_or_else(|| "the archive is not an area of g_AreaLoads".to_string());
        let program = entry(PROGRAM_ADDRESS);
        let scenes = entry(SCENE_TABLE).and_then(|(_, bytes)| SceneTable::decode(bytes).ok()).map_or(Vec::new(), |table| table.records().to_vec());
        let actors = match (&exe, &area, program) {
            (Err(error), _, _) | (_, Err(error), _) => Err(error.clone()),
            (_, _, None) => Err(format!("the archive has no area program at {PROGRAM_ADDRESS:#010X}")),
            (Ok(exe), Ok(area), Some((_, program))) => read_actors(exe, *area, program, &scenes),
        };
        let zones = match (&exe, &area) {
            (Ok(exe), Ok(area)) => exe.zones(*area).map_err(|error| error.to_string()),
            (Err(error), _) | (_, Err(error)) => Err(error.clone()),
        };
        let owned = |found: Option<(usize, &[u8])>| found.map(|(index, bytes)| (index, bytes.to_vec()));
        Ok(Self {
            bundle,
            quads,
            vram,
            scene_name,
            unwritten,
            battle: owned(entry(BATTLE_GRID)),
            program: owned(program),
            encounters: owned(entry(ENCOUNTERS)),
            scenes,
            actors,
            zones,
            facings: exe.as_ref().ok().and_then(|exe| exe.facing_steps().ok()),
            facing_scripts: sources.game_code.and_then(|code| facing_scripts(code).ok()),
        })
    }

    pub fn width(&self) -> usize {
        usize::from(self.bundle.width)
    }

    pub fn height(&self) -> usize {
        usize::from(self.bundle.height)
    }

    /// The column and row of a cell.
    pub fn column_row(&self, cell: usize) -> (usize, usize) {
        let width = self.width().max(1);
        (cell % width, cell / width)
    }

    /// The model-space centre of the map, at its mean corner height.
    pub fn centre(&self) -> [f32; 3] {
        let heights: i64 = self.bundle.cells.iter().flat_map(|cell| cell.heights).map(i64::from).sum();
        let mean = heights as f32 / (self.bundle.cells.len().max(1) * CELL_BYTES) as f32;
        let unit = CELL_UNITS as f32;
        [self.width() as f32 * unit / 2.0, mean * HEIGHT_SCALE as f32, self.height() as f32 * unit / 2.0]
    }

    /// The battle-grid value of a cell: two cells a byte, the even one in the high nibble.
    pub fn battle_value(&self, cell: usize) -> Option<u8> {
        let (_, grid) = self.battle.as_ref()?;
        let byte = *grid.get(cell >> 1)?;
        Some(if cell & 1 == 1 { byte & 0x0F } else { byte >> 4 })
    }

    /// The zones that hold a cell, in scan order; `func_801B3C3C` takes the first.
    pub fn zones_at(&self, cell: usize) -> Vec<(usize, Zone)> {
        let (column, row) = self.column_row(cell);
        let (Ok(x), Ok(y)) = (u8::try_from(column), u8::try_from(row)) else { return Vec::new() };
        self.zones.as_ref().map_or(Vec::new(), |zones| zones.iter().copied().enumerate().filter(|(_, zone)| zone.holds(x, y)).collect())
    }

    /// The encounter block, when the area ships one that parses.
    pub fn encounter_block(&self) -> Option<EncounterBlock> {
        EncounterBlock::parse(&self.encounters.as_ref()?.1).ok()
    }

    /// The actors, or none when the stream cannot be read.
    pub fn actor_list(&self) -> &[Actor] {
        self.actors.as_deref().unwrap_or(&[])
    }
}

/// Walks the area's setup stream (`g_AreaLoads[area]` word 0) and joins each placing record to the
/// scene record its id names.
fn read_actors(exe: &Executable<'_>, area: usize, program: &[u8], scenes: &[SceneRecord]) -> Result<Vec<Actor>, String> {
    let offset = |address: u32| address.checked_sub(PROGRAM_ADDRESS).map(|offset| offset as usize);
    let load = exe.area_load(area).map_err(|error| error.to_string())?;
    let at = offset(load).filter(|&at| at + 4 <= program.len()).ok_or_else(|| format!("g_AreaLoads[{area}] = {load:#010X} is outside the area program"))?;
    let start = u32::from_le_bytes([program[at], program[at + 1], program[at + 2], program[at + 3]]);
    let start = offset(start).ok_or_else(|| format!("the setup stream {start:#010X} is outside the area program"))?;
    let stream = setup::walk(program, start).map_err(|error| error.to_string())?;
    Ok(stream
        .records
        .into_iter()
        .filter_map(|record| {
            let placement = record.placement(program)?;
            let scene = placement.scene.and_then(|id| scenes.iter().find(|scene| scene.id == id).copied());
            Some(Actor { record, placement, scene })
        })
        .collect())
}
