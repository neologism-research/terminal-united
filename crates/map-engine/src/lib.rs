//! Map parsing, startup validation, collision, portals, and interactable lookup.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shared::{Dir, InteractableDto, InteractableKind, MapSnapshot, PortalDto, Pos, RoomId};
use thiserror::Error;

const PLAZA_JSON: &str = include_str!("../maps/plaza.json");
const CASINO_JSON: &str = include_str!("../maps/casino.json");
const ARCADE_JSON: &str = include_str!("../maps/arcade.json");
const CLUBHOUSE_JSON: &str = include_str!("../maps/clubhouse.json");

#[derive(Debug, Error)]
pub enum MapError {
    #[error("failed to parse map json: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("map '{map}' has invalid dimensions {width}x{height}")]
    InvalidDimensions {
        map: String,
        width: i32,
        height: i32,
    },
    #[error("map '{map}' {layer} layer row count {actual} != height {expected}")]
    RowCountMismatch {
        map: String,
        layer: &'static str,
        actual: usize,
        expected: usize,
    },
    #[error("map '{map}' {layer} layer row {row} width {actual} != width {expected}")]
    RowWidthMismatch {
        map: String,
        layer: &'static str,
        row: usize,
        actual: usize,
        expected: usize,
    },
    #[error("map '{map}' outer border at ({x}, {y}) must be a wall")]
    OpenBorder { map: String, x: i32, y: i32 },
    #[error("map '{map}' missing 'default' spawn")]
    MissingDefaultSpawn { map: String },
    #[error("map '{map}' spawn '{spawn}' at ({x}, {y}) is not walkable or out of bounds")]
    InvalidSpawn {
        map: String,
        spawn: String,
        x: i32,
        y: i32,
    },
    #[error("map '{map}' portal at ({x}, {y}) is not walkable or out of bounds")]
    InvalidPortalTile { map: String, x: i32, y: i32 },
    #[error("map '{map}' portal target room '{target:?}' spawn '{spawn}' does not exist")]
    UnresolvedPortal {
        map: String,
        target: RoomId,
        spawn: String,
    },
    #[error("map '{map}' interactable '{label}' at ({x}, {y}) has no walkable adjacent tile")]
    UnreachableInteractable {
        map: String,
        label: String,
        x: i32,
        y: i32,
    },
    #[error("map '{map}' contains unknown collision glyph '{glyph}' at ({x}, {y})")]
    UnknownCollisionGlyph {
        map: String,
        glyph: char,
        x: i32,
        y: i32,
    },
    #[error("missing required room map '{0:?}'")]
    MissingRoom(RoomId),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct RawLayers {
    visuals: Vec<String>,
    collision: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct RawMap {
    id: RoomId,
    name: String,
    width: i32,
    height: i32,
    layers: RawLayers,
    spawns: BTreeMap<String, Pos>,
    portals: Vec<PortalDto>,
    #[serde(default)]
    interactables: Vec<InteractableDto>,
}

/// Validated, immutable room map owned by the server.
#[derive(Debug, Clone)]
pub struct ParsedMap {
    pub id: RoomId,
    pub name: String,
    pub width: i32,
    pub height: i32,
    pub visuals: Vec<String>,
    walkable: Vec<bool>,
    pub spawns: BTreeMap<String, Pos>,
    pub portals: Vec<PortalDto>,
    pub interactables: Vec<InteractableDto>,
}

impl ParsedMap {
    /// Parse and validate a single map JSON document.
    pub fn from_json_str(json: &str) -> Result<Self, MapError> {
        let raw: RawMap = serde_json::from_str(json)?;
        Self::from_raw(raw)
    }

    fn from_raw(raw: RawMap) -> Result<Self, MapError> {
        let map_name = raw.id.as_str().to_owned();
        if raw.width < 3 || raw.height < 3 {
            return Err(MapError::InvalidDimensions {
                map: map_name,
                width: raw.width,
                height: raw.height,
            });
        }
        let w = raw.width as usize;
        let h = raw.height as usize;

        for (layer_name, rows) in [
            ("visuals", &raw.layers.visuals),
            ("collision", &raw.layers.collision),
        ] {
            if rows.len() != h {
                return Err(MapError::RowCountMismatch {
                    map: map_name,
                    layer: layer_name,
                    actual: rows.len(),
                    expected: h,
                });
            }
            for (row_idx, row) in rows.iter().enumerate() {
                let actual = row.chars().count();
                if actual != w {
                    return Err(MapError::RowWidthMismatch {
                        map: map_name,
                        layer: layer_name,
                        row: row_idx,
                        actual,
                        expected: w,
                    });
                }
            }
        }

        let mut walkable = vec![false; w * h];
        for (y, row) in raw.layers.collision.iter().enumerate() {
            for (x, ch) in row.chars().enumerate() {
                let is_open = match ch {
                    '.' | ' ' | ',' | '+' | 'C' | 'A' | 'B' => true,
                    '#' | '~' | 'T' => false,
                    other => {
                        return Err(MapError::UnknownCollisionGlyph {
                            map: map_name,
                            glyph: other,
                            x: x as i32,
                            y: y as i32,
                        });
                    }
                };
                walkable[y * w + x] = is_open;
            }
        }

        let parsed = Self {
            id: raw.id,
            name: raw.name,
            width: raw.width,
            height: raw.height,
            visuals: raw.layers.visuals,
            walkable,
            spawns: raw.spawns,
            portals: raw.portals,
            interactables: raw.interactables,
        };

        // 1. Outer border must be walls (not walkable).
        for x in 0..parsed.width {
            if parsed.is_walkable(Pos::new(x, 0)) {
                return Err(MapError::OpenBorder {
                    map: map_name,
                    x,
                    y: 0,
                });
            }
            if parsed.is_walkable(Pos::new(x, parsed.height - 1)) {
                return Err(MapError::OpenBorder {
                    map: map_name,
                    x,
                    y: parsed.height - 1,
                });
            }
        }
        for y in 0..parsed.height {
            if parsed.is_walkable(Pos::new(0, y)) {
                return Err(MapError::OpenBorder {
                    map: map_name,
                    x: 0,
                    y,
                });
            }
            if parsed.is_walkable(Pos::new(parsed.width - 1, y)) {
                return Err(MapError::OpenBorder {
                    map: map_name,
                    x: parsed.width - 1,
                    y,
                });
            }
        }

        // 2. Spawns must exist (including `default`) and be walkable.
        if !parsed.spawns.contains_key("default") {
            return Err(MapError::MissingDefaultSpawn { map: map_name });
        }
        for (spawn_name, &pos) in &parsed.spawns {
            if !parsed.is_walkable(pos) {
                return Err(MapError::InvalidSpawn {
                    map: map_name,
                    spawn: spawn_name.clone(),
                    x: pos.x,
                    y: pos.y,
                });
            }
        }

        // 3. Portal tiles must be walkable.
        for portal in &parsed.portals {
            if !parsed.is_walkable(Pos::new(portal.x, portal.y)) {
                return Err(MapError::InvalidPortalTile {
                    map: map_name,
                    x: portal.x,
                    y: portal.y,
                });
            }
        }

        // 4. Every interactable must be in bounds and have at least one walkable adjacent tile.
        for item in &parsed.interactables {
            let pos = Pos::new(item.x, item.y);
            let in_bounds =
                pos.x >= 0 && pos.y >= 0 && pos.x < parsed.width && pos.y < parsed.height;
            let has_adjacent_walkable = [Dir::Up, Dir::Down, Dir::Left, Dir::Right]
                .into_iter()
                .any(|d| parsed.is_walkable(pos.step(d)));
            if !in_bounds || !has_adjacent_walkable {
                return Err(MapError::UnreachableInteractable {
                    map: map_name,
                    label: item.label.clone(),
                    x: item.x,
                    y: item.y,
                });
            }
        }

        Ok(parsed)
    }

    /// Check if tile coordinate is in bounds and walkable.
    pub fn is_walkable(&self, pos: Pos) -> bool {
        if pos.x < 0 || pos.y < 0 || pos.x >= self.width || pos.y >= self.height {
            return false;
        }
        let idx = (pos.y as usize) * (self.width as usize) + (pos.x as usize);
        self.walkable.get(idx).copied().unwrap_or(false)
    }

    /// Attempt to step one tile from `pos` in `dir`; returns `Some(next)` if walkable.
    pub fn try_step(&self, pos: Pos, dir: Dir) -> Option<Pos> {
        let next = pos.step(dir);
        self.is_walkable(next).then_some(next)
    }

    /// Look up a named spawn point, falling back to `default`.
    pub fn resolve_spawn(&self, name: Option<&str>) -> Pos {
        if let Some(key) = name
            && let Some(&pos) = self.spawns.get(key)
        {
            return pos;
        }
        self.spawns
            .get("default")
            .copied()
            .unwrap_or(Pos::new(1, 1))
    }

    /// Return the portal on `pos`, if any.
    pub fn portal_at(&self, pos: Pos) -> Option<&PortalDto> {
        self.portals.iter().find(|p| p.x == pos.x && p.y == pos.y)
    }

    /// Find an interactable station directly faced by `(pos, facing)`, or any adjacent one.
    pub fn interactable_for(&self, pos: Pos, facing: Dir) -> Option<&InteractableDto> {
        let front = pos.step(facing);
        if let Some(found) = self
            .interactables
            .iter()
            .find(|i| i.x == front.x && i.y == front.y)
        {
            return Some(found);
        }
        for dir in [Dir::Up, Dir::Down, Dir::Left, Dir::Right] {
            let adj = pos.step(dir);
            if let Some(found) = self
                .interactables
                .iter()
                .find(|i| i.x == adj.x && i.y == adj.y)
            {
                return Some(found);
            }
        }
        None
    }

    /// Find the first interactable of a given kind on this map (useful for pane shortcuts).
    pub fn find_interactable_by_kind(&self, kind: InteractableKind) -> Option<&InteractableDto> {
        self.interactables.iter().find(|i| i.kind == kind)
    }

    /// Build the wire snapshot transmitted to clients on `join`.
    pub fn to_snapshot(&self) -> MapSnapshot {
        MapSnapshot {
            id: self.id,
            name: self.name.clone(),
            width: self.width,
            height: self.height,
            visuals: self.visuals.clone(),
            interactables: self.interactables.clone(),
            portals: self.portals.clone(),
        }
    }
}

/// Complete, cross-validated set of all Phase 1 room maps.
#[derive(Debug, Clone)]
pub struct WorldMaps {
    maps: BTreeMap<RoomId, ParsedMap>,
}

impl WorldMaps {
    /// Load and cross-validate all compiled maps embedded in the binary.
    pub fn load_embedded() -> Result<Self, MapError> {
        let raw_sources = [PLAZA_JSON, CASINO_JSON, ARCADE_JSON, CLUBHOUSE_JSON];
        let mut maps = BTreeMap::new();
        for src in raw_sources {
            let parsed = ParsedMap::from_json_str(src)?;
            maps.insert(parsed.id, parsed);
        }
        Self::validate_world(maps)
    }

    fn validate_world(maps: BTreeMap<RoomId, ParsedMap>) -> Result<Self, MapError> {
        for room_id in RoomId::ALL {
            if !maps.contains_key(&room_id) {
                return Err(MapError::MissingRoom(room_id));
            }
        }

        // Verify every portal resolves to a real target room + walkable spawn.
        for map in maps.values() {
            for portal in &map.portals {
                let target_map =
                    maps.get(&portal.room)
                        .ok_or_else(|| MapError::UnresolvedPortal {
                            map: map.id.as_str().to_owned(),
                            target: portal.room,
                            spawn: portal.spawn.clone(),
                        })?;
                if !target_map.spawns.contains_key(&portal.spawn) {
                    return Err(MapError::UnresolvedPortal {
                        map: map.id.as_str().to_owned(),
                        target: portal.room,
                        spawn: portal.spawn.clone(),
                    });
                }
            }
        }

        Ok(Self { maps })
    }

    /// Borrow a validated map by `RoomId`.
    pub fn get(&self, id: RoomId) -> Option<&ParsedMap> {
        self.maps.get(&id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_maps_load_and_cross_validate_cleanly() {
        let world = WorldMaps::load_embedded().expect("embedded maps must be valid");
        for room in RoomId::ALL {
            let map = world.get(room).expect("room present");
            assert!(map.width >= 16);
            assert!(map.height >= 12);
        }
    }

    #[test]
    fn plaza_portals_connect_to_casino_arcade_and_clubhouse_and_back() {
        let world = WorldMaps::load_embedded().expect("valid world");
        let plaza = world.get(RoomId::Plaza).expect("plaza");

        let destinations: Vec<RoomId> = plaza.portals.iter().map(|p| p.room).collect();
        assert!(destinations.contains(&RoomId::Casino));
        assert!(destinations.contains(&RoomId::Arcade));
        assert!(destinations.contains(&RoomId::Clubhouse));

        for sub_room in [RoomId::Casino, RoomId::Arcade, RoomId::Clubhouse] {
            let map = world.get(sub_room).expect("sub room");
            assert!(
                map.portals.iter().any(|p| p.room == RoomId::Plaza),
                "{sub_room:?} must have a return portal to plaza"
            );
        }
    }

    #[test]
    fn collision_blocks_outer_walls_and_allows_walkable_steps() {
        let world = WorldMaps::load_embedded().expect("valid world");
        let plaza = world.get(RoomId::Plaza).expect("plaza");
        assert!(!plaza.is_walkable(Pos::new(0, 0)));
        assert_eq!(plaza.try_step(Pos::new(1, 1), Dir::Up), None);
        assert_eq!(plaza.try_step(Pos::new(1, 1), Dir::Left), None);
        assert_eq!(
            plaza.try_step(Pos::new(1, 1), Dir::Right),
            Some(Pos::new(2, 1))
        );
    }

    #[test]
    fn parser_rejects_open_border_wall() {
        let bad_json = r######"{
            "id": "plaza",
            "name": "Bad",
            "width": 5,
            "height": 4,
            "layers": {
                "visuals":   ["##.##", "#...#", "#...#", "#####"],
                "collision": ["##.##", "#...#", "#...#", "#####"]
            },
            "spawns": { "default": { "x": 2, "y": 2 } },
            "portals": []
        }"######;
        let err = ParsedMap::from_json_str(bad_json).unwrap_err();
        assert!(matches!(err, MapError::OpenBorder { x: 2, y: 0, .. }));
    }

    #[test]
    fn parser_rejects_unwalkable_spawn() {
        let bad_json = r######"{
            "id": "plaza",
            "name": "Bad",
            "width": 5,
            "height": 4,
            "layers": {
                "visuals":   ["#####", "#.#.#", "#...#", "#####"],
                "collision": ["#####", "#.#.#", "#...#", "#####"]
            },
            "spawns": { "default": { "x": 2, "y": 1 } },
            "portals": []
        }"######;
        let err = ParsedMap::from_json_str(bad_json).unwrap_err();
        assert!(matches!(err, MapError::InvalidSpawn { .. }));
    }

    #[test]
    fn interactable_lookup_prefers_faced_station() {
        let world = WorldMaps::load_embedded().expect("valid world");
        let casino = world.get(RoomId::Casino).expect("casino");
        let table = casino
            .find_interactable_by_kind(InteractableKind::Blackjack)
            .expect("blackjack table");
        let standing = Pos::new(table.x, table.y + 1);
        let found = casino
            .interactable_for(standing, Dir::Up)
            .expect("adjacent blackjack table");
        assert_eq!(found.kind, InteractableKind::Blackjack);
    }
}
